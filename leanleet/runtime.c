// The part of Lean's runtime that a solution can need, in C that fits in one file with it.
//
// Lean's own is C++, and too large to paste into a web page. The functions behave as the ones of the
// same names there (src/runtime/object.cpp and others, Apache-2.0). There are no threads and no IO.

// The header allocates small objects itself. Those go through the functions below too.
#define malloc lc_malloc
#define free_sized lc_free_sized
#include <lean/lean.h>
#undef malloc
#undef free_sized

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// ---------------------------------------------------------------------------------------------------
// Failure

void lean_internal_panic(char const *msg) {
    fprintf(stderr, "Lean: %s\n", msg);
    abort();
}
void lean_internal_panic_out_of_memory(void) { lean_internal_panic("out of memory"); }
void lean_internal_panic_unreachable(void) { lean_internal_panic("unreachable code"); }
void lean_internal_panic_rc_overflow(void) { lean_internal_panic("reference count overflow"); }
void lean_internal_panic_overflow(void) { lean_internal_panic("size overflow"); }

lean_object *lean_panic_fn(lean_object *def, lean_object *msg) {
    fprintf(stderr, "%s\n", lean_string_cstr(msg));
    lean_dec(msg);
    return def;
}
lean_object *lean_panic_fn_borrowed(lean_object *def, lean_object *msg) {
    lean_inc(def);
    return lean_panic_fn(def, msg);
}

// ---------------------------------------------------------------------------------------------------
// Memory
//
// A word before each object holds its size. Small ones are cut from chunks and kept in a list for
// each size when they are freed, which is several times faster than malloc.

#define LC_SMALL 256
static size_t *lc_free[LC_SMALL / 8 + 1];
static char *lc_chunk, *lc_chunk_end;

static size_t *lc_alloc(size_t sz) {
    sz = (sz + 7) & ~(size_t)7;
    if (LEANLEET_PLAIN_MALLOC || sz > LC_SMALL) {
        size_t *p = malloc(sz + 8);
        if (!p) lean_internal_panic_out_of_memory();
        *p = sz;
        return p + 1;
    }
    size_t *p = lc_free[sz / 8];
    if (LEAN_LIKELY(p != 0)) {
        lc_free[sz / 8] = (size_t *)*p;
        return p;
    }
    if ((size_t)(lc_chunk_end - lc_chunk) < sz + 8) {
        size_t n = 1 << 16;
        lc_chunk = malloc(n);
        if (!lc_chunk) lean_internal_panic_out_of_memory();
        lc_chunk_end = lc_chunk + n;
    }
    p = (size_t *)lc_chunk;
    lc_chunk += sz + 8;
    *p = sz;
    return p + 1;
}

static void lc_release(void *o) {
    size_t *p = o, sz = (p[-1] + 7) & ~(size_t)7;
    if (LEANLEET_PLAIN_MALLOC || sz > LC_SMALL) {
        free(p - 1);
    } else {
        *p = (size_t)lc_free[sz / 8];
        lc_free[sz / 8] = p;
    }
}

void *lc_malloc(size_t sz) { return lc_alloc(sz - 8) - 1; }
void lc_free_sized(void *p, size_t sz) { lc_release((size_t *)p + 1); }

void lean_inc_heartbeat(void) {}
lean_object *lean_alloc_object(size_t sz) { return (lean_object *)lc_alloc(sz); }
void lean_free_object(lean_object *o) { lc_release(o); }
void lean_dealloc(void *o, size_t sz) { lc_release(o); }

// The objects that an object refers to.
static lean_object **lc_children(lean_object *o, size_t *n) {
    unsigned tag = lean_ptr_tag(o);
    if (tag <= LeanMaxCtorTag) {
        *n = lean_ctor_num_objs(o);
        return ((lean_ctor_object *)o)->m_objs;
    }
    switch (tag) {
    case LeanArray:
        *n = lean_array_size(o);
        return lean_array_cptr(o);
    case LeanClosure:
        *n = lean_closure_num_fixed(o);
        return lean_closure_arg_cptr(o);
    case LeanThunk:
        *n = 2;
        return (lean_object **)&((lean_thunk_object *)o)->m_value;
    case LeanRef:
        *n = 1;
        return (lean_object **)&((lean_ref_object *)o)->m_value;
    default:
        *n = 0;
        return 0;
    }
}

// The objects still to free are in a list through the words that held their sizes, as freeing a long
// list by recursion would overflow the stack. The size moves to the count, which is no longer needed.
void lean_dec_ref_cold(lean_object *o) {
    lean_object *todo = o;
    size_t size = ((size_t *)o)[-1];
    ((size_t *)o)[-1] = 0;
    o->m_rc = (int)(unsigned)size;
    while (todo) {
        o = todo;
        todo = (lean_object *)((size_t *)o)[-1];
        size_t n;
        lean_object **children = lc_children(o, &n);
        for (size_t i = 0; i < n; i++) {
            lean_object *c = children[i];
            if (!c || lean_is_scalar(c) || c->m_rc == 0) continue;
            if (c->m_rc > 1) {
                c->m_rc--;
                continue;
            }
            size = ((size_t *)c)[-1];
            ((size_t *)c)[-1] = (size_t)todo;
            c->m_rc = (int)(unsigned)size;
            todo = c;
        }
        ((size_t *)o)[-1] = (unsigned)o->m_rc;
        lc_release(o);
    }
}

void lean_inc_ref_huge_n(lean_object *o, size_t n) {
    if (o->m_rc == 0) return;
    if (n > (size_t)(INT_MAX - o->m_rc)) lean_internal_panic_rc_overflow();
    o->m_rc += (int)n;
}

// Constants are never freed, nor changed in place.
void lean_mark_persistent(lean_object *o) {
    if (!o || lean_is_scalar(o) || o->m_rc == 0) return;
    o->m_rc = 0;
    size_t n;
    lean_object **children = lc_children(o, &n);
    for (size_t i = 0; i < n; i++) lean_mark_persistent(children[i]);
}

lean_object *lean_obj_once_cold(lean_object **loc, lean_once_cell_t *tok, lean_object *(*init)(void)) {
    lean_object *r = init();
    lean_mark_persistent(r);
    *loc = r;
    tok->state = 1;
    return r;
}
#define LC_ONCE(T, N)                                                        \
    T lean_##N##_once_cold(T *loc, lean_once_cell_t *tok, T (*init)(void)) { \
        *loc = init();                                                       \
        tok->state = 1;                                                      \
        return *loc;                                                         \
    }
LC_ONCE(uint8_t, uint8)
LC_ONCE(uint16_t, uint16)
LC_ONCE(uint32_t, uint32)
LC_ONCE(uint64_t, uint64)
LC_ONCE(size_t, usize)
LC_ONCE(double, float)
LC_ONCE(float, float32)

// ---------------------------------------------------------------------------------------------------
// Functions as values

static lean_object *lc_call(void *f, unsigned n, lean_object **a) {
#define O lean_object *
#define F(...) ((O(*)(__VA_ARGS__))f)
    switch (n) {
    case 1: return F(O)(a[0]);
    case 2: return F(O, O)(a[0], a[1]);
    case 3: return F(O, O, O)(a[0], a[1], a[2]);
    case 4: return F(O, O, O, O)(a[0], a[1], a[2], a[3]);
    case 5: return F(O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4]);
    case 6: return F(O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5]);
    case 7: return F(O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6]);
    case 8: return F(O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]);
    case 9: return F(O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]);
    case 10:
        return F(O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9]);
    case 11:
        return F(O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8],
                                                  a[9], a[10]);
    case 12:
        return F(O, O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7],
                                                     a[8], a[9], a[10], a[11]);
    case 13:
        return F(O, O, O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7],
                                                        a[8], a[9], a[10], a[11], a[12]);
    case 14:
        return F(O, O, O, O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7],
                                                           a[8], a[9], a[10], a[11], a[12], a[13]);
    case 15:
        return F(O, O, O, O, O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6],
                                                              a[7], a[8], a[9], a[10], a[11], a[12],
                                                              a[13], a[14]);
    case 16:
        return F(O, O, O, O, O, O, O, O, O, O, O, O, O, O, O, O)(a[0], a[1], a[2], a[3], a[4], a[5], a[6],
                                                                 a[7], a[8], a[9], a[10], a[11], a[12],
                                                                 a[13], a[14], a[15]);
    default: return F(O *)(a); // More come as an array.
    }
#undef F
#undef O
}

lean_object *lean_apply_n(lean_object *f, unsigned n, lean_object **as) {
    while (n > 0) {
        if (lean_is_scalar(f)) { // A proof, which is not there any more.
            for (unsigned i = 0; i < n; i++) lean_dec(as[i]);
            return f;
        }
        unsigned arity = lean_closure_arity(f), fixed = lean_closure_num_fixed(f);
        lean_object **held = lean_closure_arg_cptr(f);
        void *fun = lean_closure_fun(f);
        unsigned take = arity - fixed < n ? arity - fixed : n;
        bool full = fixed + take == arity, own = lean_is_exclusive(f);
        lean_object *r = full ? 0 : lean_alloc_closure(fun, arity, fixed + take);
        lean_object *args[full ? arity : 1];
        lean_object **to = full ? args : lean_closure_arg_cptr(r);
        for (unsigned i = 0; i < fixed; i++) {
            to[i] = held[i];
            if (!own) lean_inc(to[i]);
        }
        for (unsigned i = 0; i < take; i++) to[fixed + i] = as[i];
        if (own) lean_free_object(f);
        else lean_dec_ref(f);
        f = full ? lc_call(fun, arity, args) : r;
        as += take;
        n -= take;
    }
    return f;
}
lean_object *lean_apply_m(lean_object *f, unsigned n, lean_object **as) { return lean_apply_n(f, n, as); }

#define P(i) lean_object *a##i
#define APPLY(N, PARAMS, ...)                         \
    lean_object *lean_apply_##N PARAMS {              \
        lean_object *as[] = {__VA_ARGS__};            \
        return lean_apply_n(f, N, as);                \
    }
APPLY(1, (lean_object *f, P(1)), a1)
APPLY(2, (lean_object *f, P(1), P(2)), a1, a2)
APPLY(3, (lean_object *f, P(1), P(2), P(3)), a1, a2, a3)
APPLY(4, (lean_object *f, P(1), P(2), P(3), P(4)), a1, a2, a3, a4)
APPLY(5, (lean_object *f, P(1), P(2), P(3), P(4), P(5)), a1, a2, a3, a4, a5)
APPLY(6, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6)), a1, a2, a3, a4, a5, a6)
APPLY(7, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7)), a1, a2, a3, a4, a5, a6, a7)
APPLY(8, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8)), a1, a2, a3, a4, a5, a6, a7, a8)
APPLY(9, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9)), a1, a2, a3, a4, a5, a6, a7,
      a8, a9)
APPLY(10, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10)), a1, a2, a3, a4, a5,
      a6, a7, a8, a9, a10)
APPLY(11, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11)), a1, a2, a3,
      a4, a5, a6, a7, a8, a9, a10, a11)
APPLY(12, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11), P(12)), a1,
      a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12)
APPLY(13, (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11), P(12), P(13)),
      a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13)
APPLY(14,
      (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11), P(12), P(13),
       P(14)),
      a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14)
APPLY(15,
      (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11), P(12), P(13),
       P(14), P(15)),
      a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15)
APPLY(16,
      (lean_object *f, P(1), P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10), P(11), P(12), P(13),
       P(14), P(15), P(16)),
      a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16)

lean_object *lean_thunk_get_core(lean_object *t) {
    lean_thunk_object *o = (lean_thunk_object *)t;
    lean_object *c = o->m_closure;
    if (c) {
        o->m_closure = 0;
        lean_object *r = lean_apply_1(c, lean_box(0));
        if (t->m_rc == 0) lean_mark_persistent(r);
        o->m_value = r;
    }
    return o->m_value;
}

lean_object *lean_st_mk_ref(lean_object *a) {
    lean_ref_object *o = (lean_ref_object *)lean_alloc_object(sizeof(lean_ref_object));
    lean_set_st_header((lean_object *)o, LeanRef, 0);
    o->m_value = a;
    return (lean_object *)o;
}
lean_object *lean_st_ref_get(lean_object *ref) {
    lean_object *a = lean_to_ref(ref)->m_value;
    lean_inc(a);
    return a;
}
lean_object *lean_st_ref_take(lean_object *ref) {
    lean_object *a = lean_to_ref(ref)->m_value;
    lean_to_ref(ref)->m_value = 0;
    return a;
}
lean_object *lean_st_ref_swap(lean_object *ref, lean_object *a) {
    lean_object *old = lean_to_ref(ref)->m_value;
    lean_to_ref(ref)->m_value = a;
    return old;
}
lean_object *lean_st_ref_put(lean_object *ref, lean_object *a) {
    lean_object *old = lean_st_ref_swap(ref, a);
    if (old) lean_dec(old);
    return lean_box(0);
}

// To the output that LeetCode shows, where Lean's goes to the error output.
lean_object *lean_dbg_trace(lean_object *s, lean_object *fn) {
    printf("%s\n", lean_string_cstr(s));
    lean_dec(s);
    return lean_apply_1(fn, lean_box(0));
}
lean_object *lean_dbg_trace_if_shared(lean_object *s, lean_object *a) {
    if (!lean_is_scalar(a) && !lean_is_exclusive(a)) printf("shared RC %s\n", lean_string_cstr(s));
    return a;
}

lean_object *lean_system_platform_nbits(lean_object *unit) { return lean_box(64); }

// ---------------------------------------------------------------------------------------------------
// Arrays

lean_object *lean_copy_expand_array(lean_object *a, bool expand) {
    size_t n = lean_array_size(a), cap = lean_array_capacity(a);
    if (expand) cap = cap < 4 ? 8 : cap * 2;
    lean_object *r = lean_alloc_array(n, cap);
    lean_object **from = lean_array_cptr(a), **to = lean_array_cptr(r);
    memcpy(to, from, n * sizeof(lean_object *));
    if (lean_is_exclusive(a)) {
        lean_free_object(a);
    } else {
        for (size_t i = 0; i < n; i++) lean_inc(to[i]);
        lean_dec(a);
    }
    return r;
}
lean_object *lean_copy_expand_array_nonlinear(lean_object *a, bool expand) {
    return lean_copy_expand_array(a, expand);
}

lean_object *lean_array_push(lean_object *a, lean_object *v) {
    bool full = lean_array_size(a) == lean_array_capacity(a);
    if (full || !lean_is_exclusive(a)) a = lean_copy_expand_array(a, full);
    size_t n = lean_array_size(a);
    lean_array_cptr(a)[n] = v;
    lean_array_set_size(a, n + 1);
    return a;
}

lean_object *lean_mk_array(lean_object *n, lean_object *v) {
    if (!lean_is_scalar(n)) lean_internal_panic_out_of_memory();
    size_t size = lean_unbox(n);
    lean_object *r = lean_alloc_array(size, size);
    for (size_t i = 0; i < size; i++) lean_array_cptr(r)[i] = v;
    if (size == 0) lean_dec(v);
    else if (!lean_is_scalar(v)) lean_inc_ref_n(v, size - 1);
    return r;
}

lean_object *lean_array_get_panic(lean_object *def) {
    return lean_panic_fn(def, lean_mk_ascii_string_unchecked("Error: index out of bounds"));
}
lean_object *lean_array_set_panic(lean_object *a, lean_object *v) {
    lean_dec(v);
    return lean_panic_fn(a, lean_mk_ascii_string_unchecked("Error: index out of bounds"));
}

lean_object *lean_array_mk(lean_object *list) {
    lean_object *r = lean_alloc_array(0, 8);
    for (lean_object *l = list; !lean_is_scalar(l); l = lean_ctor_get(l, 1)) {
        lean_inc(lean_ctor_get(l, 0));
        r = lean_array_push(r, lean_ctor_get(l, 0));
    }
    lean_dec(list);
    return r;
}
lean_object *lean_array_to_list(lean_object *a) {
    lean_object *r = lean_box(0);
    for (size_t i = lean_array_size(a); i-- > 0;) {
        lean_object *c = lean_alloc_ctor(1, 2, 0);
        lean_ctor_set(c, 0, lean_array_get_core(a, i));
        lean_inc(lean_ctor_get(c, 0));
        lean_ctor_set(c, 1, r);
        r = c;
    }
    lean_dec(a);
    return r;
}

// Arrays of bytes and of floating-point numbers.

lean_object *lean_copy_sarray(lean_object *a, size_t cap) {
    unsigned elem = lean_sarray_elem_size(a);
    size_t n = lean_sarray_size(a);
    lean_object *r = lean_alloc_sarray(elem, n, cap);
    memcpy(lean_sarray_cptr(r), lean_sarray_cptr(a), elem * n);
    lean_dec_ref(a);
    return r;
}
lean_object *lean_copy_sarray_nonlinear(lean_object *a, size_t cap) { return lean_copy_sarray(a, cap); }

static lean_object *lc_sarray_reserve(lean_object *a, size_t n) {
    size_t cap = lean_sarray_capacity(a);
    if (n > cap) return lean_copy_sarray(a, n * 2 + 8);
    return lean_is_exclusive(a) ? a : lean_copy_sarray(a, cap);
}
bool lean_sarray_eq_cold(lean_object *a, lean_object *b) {
    return memcmp(lean_sarray_cptr(a), lean_sarray_cptr(b), lean_sarray_elem_size(a) * lean_sarray_size(a)) == 0;
}
lean_object *lean_byte_array_push(lean_object *a, uint8_t b) {
    size_t n = lean_sarray_size(a);
    a = lc_sarray_reserve(a, n + 1);
    lean_sarray_cptr(a)[n] = b;
    lean_sarray_set_size(a, n + 1);
    return a;
}
lean_object *lean_float_array_push(lean_object *a, double d) {
    size_t n = lean_sarray_size(a);
    a = lc_sarray_reserve(a, n + 1);
    ((double *)lean_sarray_cptr(a))[n] = d;
    lean_sarray_set_size(a, n + 1);
    return a;
}
lean_object *lean_byte_array_mk(lean_object *a) {
    size_t n = lean_array_size(a);
    lean_object *r = lean_alloc_sarray(1, n, n);
    for (size_t i = 0; i < n; i++) lean_sarray_cptr(r)[i] = lean_unbox(lean_array_get_core(a, i));
    lean_dec(a);
    return r;
}
lean_object *lean_byte_array_data(lean_object *a) {
    size_t n = lean_sarray_size(a);
    lean_object *r = lean_alloc_array(n, n);
    for (size_t i = 0; i < n; i++) lean_array_cptr(r)[i] = lean_box(lean_sarray_cptr(a)[i]);
    lean_dec(a);
    return r;
}
lean_object *lean_float_array_mk(lean_object *a) {
    size_t n = lean_array_size(a);
    lean_object *r = lean_alloc_sarray(8, n, n);
    for (size_t i = 0; i < n; i++) lean_float_array_cptr(r)[i] = lean_unbox_float(lean_array_get_core(a, i));
    lean_dec(a);
    return r;
}
lean_object *lean_float_array_data(lean_object *a) {
    size_t n = lean_sarray_size(a);
    lean_object *r = lean_alloc_array(n, n);
    for (size_t i = 0; i < n; i++) lean_array_cptr(r)[i] = lean_box_float(lean_float_array_cptr(a)[i]);
    lean_dec(a);
    return r;
}
lean_object *lean_byte_array_copy_slice(lean_object *src, lean_object *from, lean_object *dest, lean_object *to,
                                        lean_object *len, uint8_t exact) {
    size_t n = lean_sarray_size(src), m = lean_sarray_size(dest);
    size_t i = lean_is_scalar(from) ? lean_unbox(from) : SIZE_MAX, j = lean_is_scalar(to) ? lean_unbox(to) : SIZE_MAX;
    size_t k = lean_is_scalar(len) ? lean_unbox(len) : SIZE_MAX;
    if (i >= n || k == 0) return dest;
    if (k > n - i) k = n - i;
    if (j > m) j = m;
    size_t size = j + k > m ? j + k : m;
    dest = lc_sarray_reserve(dest, size);
    memmove(lean_sarray_cptr(dest) + j, lean_sarray_cptr(src) + i, k);
    lean_sarray_set_size(dest, size);
    return dest;
}

// ---------------------------------------------------------------------------------------------------
// Strings

static bool lc_utf8_first(unsigned char c) { return (c & 0xc0) != 0x80 && c < 0xf8; }
static unsigned lc_utf8_size(unsigned char c) {
    return (c & 0xe0) == 0xc0 ? 2 : (c & 0xf0) == 0xe0 ? 3 : (c & 0xf8) == 0xf0 ? 4 : 1;
}
static unsigned lc_utf8_put(char *d, uint32_t c) {
    if (c < 0x80) return d[0] = c, 1;
    if (c < 0x800) return d[0] = 0xc0 | c >> 6, d[1] = 0x80 | (c & 0x3f), 2;
    if (c < 0x10000)
        return d[0] = 0xe0 | c >> 12, d[1] = 0x80 | (c >> 6 & 0x3f), d[2] = 0x80 | (c & 0x3f), 3;
    return d[0] = 0xf0 | c >> 18, d[1] = 0x80 | (c >> 12 & 0x3f), d[2] = 0x80 | (c >> 6 & 0x3f),
           d[3] = 0x80 | (c & 0x3f), 4;
}
static bool lc_utf8_get(char const *str, size_t size, size_t i, uint32_t *r) {
    unsigned char const *s = (unsigned char const *)str + i;
    uint32_t c = s[0];
    if (c < 0x80) return *r = c, true;
    if ((c & 0xe0) == 0xc0 && i + 1 < size) {
        *r = (c & 0x1f) << 6 | (s[1] & 0x3f);
        return *r >= 0x80;
    }
    if ((c & 0xf0) == 0xe0 && i + 2 < size) {
        *r = (c & 0x0f) << 12 | (s[1] & 0x3f) << 6 | (s[2] & 0x3f);
        return *r >= 0x800 && (*r < 0xd800 || *r > 0xdfff);
    }
    if ((c & 0xf8) == 0xf0 && i + 3 < size) {
        *r = (c & 0x07) << 18 | (s[1] & 0x3f) << 12 | (s[2] & 0x3f) << 6 | (s[3] & 0x3f);
        return *r >= 0x10000 && *r <= 0x10ffff;
    }
    return false;
}

size_t lean_utf8_n_strlen(char const *s, size_t n) {
    size_t len = 0;
    for (size_t i = 0; i < n; i++) len += lc_utf8_first(s[i]);
    return len;
}
lean_object *lean_mk_string_unchecked(char const *s, size_t sz, size_t len) {
    lean_object *r = lean_alloc_string(sz + 1, sz + 1, len);
    memcpy(lean_to_string(r)->m_data, s, sz);
    lean_to_string(r)->m_data[sz] = 0;
    return r;
}
lean_object *lean_mk_string_from_bytes_unchecked(char const *s, size_t sz) {
    return lean_mk_string_unchecked(s, sz, lean_utf8_n_strlen(s, sz));
}
// LeetCode's text is ASCII, so this is not checked either.
lean_object *lean_mk_string(char const *s) { return lean_mk_string_from_bytes_unchecked(s, strlen(s)); }
lean_object *lean_mk_ascii_string_unchecked(char const *s) {
    size_t n = strlen(s);
    return lean_mk_string_unchecked(s, n, n);
}

lean_object *lean_copy_string(lean_object *s, size_t cap) {
    size_t sz = lean_string_size(s);
    lean_object *r = lean_alloc_string(sz, cap, lean_string_len(s));
    memcpy(lean_to_string(r)->m_data, lean_string_cstr(s), sz);
    lean_dec_ref(s);
    return r;
}
lean_object *lean_copy_string_nonlinear(lean_object *s, size_t cap) { return lean_copy_string(s, cap); }

static lean_object *lc_string_reserve(lean_object *s, size_t extra) {
    size_t sz = lean_string_size(s);
    if (lean_is_exclusive(s) && sz + extra <= lean_string_capacity(s)) return s;
    return lean_copy_string(s, (sz + extra) * 2);
}
lean_object *lean_string_push_cold(lean_object *s, uint32_t c) {
    return lean_string_push(lc_string_reserve(s, 5), c);
}
lean_object *lean_string_append(lean_object *s, lean_object *t) {
    size_t n = lean_string_size(s), m = lean_string_size(t) - 1, len = lean_string_len(t);
    s = lc_string_reserve(s, m);
    lean_string_object *o = lean_to_string(s);
    memcpy(o->m_data + n - 1, lean_string_cstr(t), m);
    o->m_size = n + m;
    o->m_length += len;
    o->m_data[n + m - 1] = 0;
    return s;
}

static int lc_memcmp(void const *a, size_t n, void const *b, size_t m) {
    int r = memcmp(a, b, n < m ? n : m);
    return r ? r : n < m ? -1 : n > m;
}
static int lc_string_cmp(lean_object *s, lean_object *t) {
    return lc_memcmp(lean_string_cstr(s), lean_string_size(s) - 1, lean_string_cstr(t), lean_string_size(t) - 1);
}
static uint8_t lc_ordering(int r) { return r < 0 ? 0 : r > 0 ? 2 : 1; }

bool lean_string_eq_cold(lean_object *s, lean_object *t) {
    return memcmp(lean_string_cstr(s), lean_string_cstr(t), lean_string_size(s)) == 0;
}
bool lean_string_lt(lean_object *s, lean_object *t) { return lc_string_cmp(s, t) < 0; }
uint8_t lean_string_compare(lean_object *s, lean_object *t) { return lc_ordering(lc_string_cmp(s, t)); }

static int lc_byte_array_cmp(lean_object *a, lean_object *b) {
    return lc_memcmp(lean_sarray_cptr(a), lean_sarray_size(a), lean_sarray_cptr(b), lean_sarray_size(b));
}
bool lean_byte_array_lt(lean_object *a, lean_object *b) { return lc_byte_array_cmp(a, b) < 0; }
uint8_t lean_byte_array_compare(lean_object *a, lean_object *b) { return lc_ordering(lc_byte_array_cmp(a, b)); }

static int lc_slice_cmp(lean_object *s, lean_object *t, lean_object *i, lean_object *j, lean_object *n) {
    return memcmp(lean_string_cstr(s) + lean_unbox(i), lean_string_cstr(t) + lean_unbox(j), lean_unbox(n));
}
uint8_t lean_string_memcmp(lean_object *s, lean_object *t, lean_object *i, lean_object *j, lean_object *n) {
    return lc_slice_cmp(s, t, i, j, n) == 0;
}
uint8_t lean_string_memcmp_lt(lean_object *s, lean_object *t, lean_object *i, lean_object *j, lean_object *n) {
    return lc_slice_cmp(s, t, i, j, n) < 0;
}
uint8_t lean_string_memcmp_compare(lean_object *s, lean_object *t, lean_object *i, lean_object *j, lean_object *n) {
    return lc_ordering(lc_slice_cmp(s, t, i, j, n));
}

lean_object *lean_string_mk(lean_object *chars) {
    lean_object *r = lean_mk_string_unchecked("", 0, 0);
    for (lean_object *l = chars; !lean_is_scalar(l); l = lean_ctor_get(l, 1))
        r = lean_string_push(r, lean_unbox_uint32(lean_ctor_get(l, 0)));
    lean_dec(chars);
    return r;
}

static bool lc_string_get(lean_object *s, lean_object *i, uint32_t *r) {
    size_t n = lean_string_size(s) - 1;
    return lean_is_scalar(i) && lean_unbox(i) < n && lc_utf8_get(lean_string_cstr(s), n, lean_unbox(i), r);
}
uint32_t lean_string_utf8_get(lean_object *s, lean_object *i) {
    uint32_t c;
    return lc_string_get(s, i, &c) ? c : lean_char_default_value();
}
uint32_t lean_string_utf8_get_fast_cold(char const *s, size_t i, size_t size, unsigned char c0) {
    uint32_t c;
    return lc_utf8_get(s, size, i, &c) ? c : lean_char_default_value();
}
lean_object *lean_string_utf8_get_opt(lean_object *s, lean_object *i) {
    uint32_t c;
    if (!lc_string_get(s, i, &c)) return lean_box(0);
    lean_object *r = lean_alloc_ctor(1, 1, 0);
    lean_ctor_set(r, 0, lean_box_uint32(c));
    return r;
}
uint32_t lean_string_utf8_get_bang(lean_object *s, lean_object *i) {
    uint32_t c;
    if (lc_string_get(s, i, &c)) return c;
    lean_panic_fn(lean_box(0), lean_mk_ascii_string_unchecked("Error: invalid `String.Pos` at `String.get!`"));
    return lean_char_default_value();
}
lean_object *lean_string_utf8_next(lean_object *s, lean_object *i) {
    if (!lean_is_scalar(i)) return lean_nat_add(i, lean_box(1));
    size_t k = lean_unbox(i);
    return lean_usize_to_nat(k + (k < lean_string_size(s) - 1 ? lc_utf8_size(lean_string_cstr(s)[k]) : 1));
}
lean_object *lean_string_utf8_next_fast_cold(size_t i, unsigned char c) { return lean_box(i + lc_utf8_size(c)); }
lean_object *lean_string_utf8_prev(lean_object *s, lean_object *i) {
    if (!lean_is_scalar(i)) return lean_nat_sub(i, lean_box(1));
    size_t k = lean_unbox(i);
    if (k == 0) return lean_box(0);
    if (k-- > lean_string_size(s) - 1) return lean_box(k);
    while (!lc_utf8_first(lean_string_cstr(s)[k])) k--;
    return lean_box(k);
}
uint8_t lean_string_is_valid_pos(lean_object *s, lean_object *i) {
    size_t n = lean_string_size(s) - 1;
    if (!lean_is_scalar(i) || lean_unbox(i) > n) return false;
    return lean_unbox(i) == n || lc_utf8_first(lean_string_cstr(s)[lean_unbox(i)]);
}
lean_object *lean_string_utf8_extract_fast(lean_object *s, lean_object *b, lean_object *e) {
    if (lean_unbox(b) >= lean_unbox(e)) return lean_mk_string_unchecked("", 0, 0);
    return lean_mk_string_from_bytes_unchecked(lean_string_cstr(s) + lean_unbox(b), lean_unbox(e) - lean_unbox(b));
}
lean_object *lean_string_utf8_extract(lean_object *s, lean_object *b0, lean_object *e0) {
    size_t b = lean_is_scalar(b0) ? lean_unbox(b0) : SIZE_MAX, e = lean_is_scalar(e0) ? lean_unbox(e0) : SIZE_MAX;
    size_t n = lean_string_size(s) - 1;
    char const *str = lean_string_cstr(s);
    if (b >= e || b >= n || !lc_utf8_first(str[b])) return lean_mk_string_unchecked("", 0, 0);
    if (e > n || (e < n && !lc_utf8_first(str[e]))) e = n;
    return lean_mk_string_from_bytes_unchecked(str + b, e - b);
}
lean_object *lean_string_utf8_set(lean_object *s, lean_object *i0, uint32_t c) {
    size_t n = lean_string_size(s) - 1;
    if (!lean_is_scalar(i0) || lean_unbox(i0) >= n) return s;
    size_t i = lean_unbox(i0);
    unsigned char old = lean_string_cstr(s)[i];
    if (old < 128 && c < 128) {
        s = lean_string_ensure_exclusive(s);
        lean_to_string(s)->m_data[i] = c;
        return s;
    }
    if (!lc_utf8_first(old)) return s;
    char put[4];
    unsigned to = lc_utf8_put(put, c), from = lc_utf8_size(old);
    lean_object *r = lean_alloc_string(n + 1 + to - from, n + 1 + to, lean_string_len(s));
    char *d = lean_to_string(r)->m_data;
    memcpy(d, lean_string_cstr(s), i);
    memcpy(d + i, put, to);
    memcpy(d + i + to, lean_string_cstr(s) + i + from, n + 1 - i - from);
    lean_dec(s);
    return r;
}
lean_object *lean_string_of_usize(size_t n) {
    char s[24];
    snprintf(s, sizeof s, "%zu", n);
    return lean_mk_ascii_string_unchecked(s);
}

uint8_t lean_string_validate_utf8(lean_object *a) {
    char const *s = (char const *)lean_sarray_cptr(a);
    uint32_t c;
    for (size_t i = 0, n = lean_sarray_size(a); i < n; i += lc_utf8_size(s[i])) {
        if (!lc_utf8_get(s, n, i, &c)) return false;
        for (unsigned k = 1; k < lc_utf8_size(s[i]); k++)
            if (lc_utf8_first(s[i + k])) return false;
    }
    return true;
}
lean_object *lean_string_from_utf8_unchecked(lean_object *a) {
    lean_object *r = lean_mk_string_from_bytes_unchecked((char const *)lean_sarray_cptr(a), lean_sarray_size(a));
    lean_dec(a);
    return r;
}
lean_object *lean_string_to_utf8(lean_object *s) {
    size_t n = lean_string_size(s) - 1;
    lean_object *r = lean_alloc_sarray(1, n, n);
    memcpy(lean_sarray_cptr(r), lean_string_cstr(s), n);
    lean_dec(s);
    return r;
}

// MurmurHash2 by Austin Appleby, who put it in the public domain.
static uint64_t lc_hash(void const *key, size_t len, uint64_t seed) {
    uint64_t const m = 0xc6a4a7935bd1e995ULL;
    uint64_t h = seed ^ (len * m);
    unsigned char const *p = key;
    for (; len >= 8; p += 8, len -= 8) {
        uint64_t k;
        memcpy(&k, p, 8);
        k *= m;
        k ^= k >> 47;
        h = (h ^ k * m) * m;
    }
    if (len > 0) {
        for (size_t i = 0; i < len; i++) h ^= (uint64_t)p[i] << 8 * i;
        h *= m;
    }
    h = (h ^ h >> 47) * m;
    return h ^ h >> 47;
}
uint64_t lean_string_hash(lean_object *s) { return lc_hash(lean_string_cstr(s), lean_string_size(s) - 1, 11); }
uint64_t lean_byte_array_hash(lean_object *a) { return lc_hash(lean_sarray_cptr(a), lean_sarray_size(a), 11); }
uint64_t lean_slice_hash(lean_object *s) {
    size_t b = lean_unbox(lean_ctor_get(s, 1)), e = lean_unbox(lean_ctor_get(s, 2));
    return lc_hash(lean_string_cstr(lean_ctor_get(s, 0)) + b, e - b, 11);
}

// ---------------------------------------------------------------------------------------------------
// Large numbers, which Lean has for what does not fit in 63 bits (Nat) or in 32 (Int)

typedef struct {
    lean_object m_header;
    bool neg;
    size_t n; // No leading zeros, so 0 for zero.
    uint32_t d[];
} lc_big;

// A number to read: either kind, without a copy.
typedef struct {
    bool neg;
    size_t n;
    uint32_t const *d;
    uint32_t small[2];
} lc_num;

static void lc_small(lc_num *r, uint64_t v, bool neg) {
    r->small[0] = (uint32_t)v;
    r->small[1] = (uint32_t)(v >> 32);
    r->n = v >> 32 ? 2 : v ? 1 : 0;
    r->neg = neg;
    r->d = r->small;
}
static void lc_read(lc_num *r, lean_object *a, bool is_int) {
    if (!lean_is_scalar(a)) {
        lc_big *b = (lc_big *)a;
        r->neg = b->neg;
        r->n = b->n;
        r->d = b->d;
    } else if (is_int) {
        int64_t v = lean_scalar_to_int64(a);
        lc_small(r, v < 0 ? -v : v, v < 0);
    } else {
        lc_small(r, lean_unbox(a), false);
    }
}

static lc_big *lc_big_alloc(size_t n) {
    lc_big *r = (lc_big *)lean_alloc_object(sizeof(lc_big) + n * 4);
    lean_set_st_header((lean_object *)r, LeanMPZ, 0);
    r->neg = false;
    r->n = n;
    memset(r->d, 0, n * 4);
    return r;
}
static lean_object *lc_done(lc_big *r, bool is_int) {
    while (r->n && !r->d[r->n - 1]) r->n--;
    if (r->n <= 2) {
        uint64_t v = (r->n > 0 ? r->d[0] : 0) | (uint64_t)(r->n > 1 ? r->d[1] : 0) << 32;
        lean_object *s = 0;
        if (!is_int && v <= LEAN_MAX_SMALL_NAT) s = lean_box(v);
        if (is_int && v <= (uint64_t)INT_MAX + r->neg) s = lean_box((unsigned)(r->neg ? -v : v));
        if (s) {
            lean_free_object((lean_object *)r);
            return s;
        }
    }
    return (lean_object *)r;
}
static lean_object *lc_from(uint64_t v, bool neg, bool is_int) {
    lc_big *r = lc_big_alloc(2);
    r->d[0] = (uint32_t)v;
    r->d[1] = (uint32_t)(v >> 32);
    r->neg = neg;
    return lc_done(r, is_int);
}

static int lc_cmp_abs(lc_num const *a, lc_num const *b) {
    if (a->n != b->n) return a->n < b->n ? -1 : 1;
    for (size_t i = a->n; i-- > 0;)
        if (a->d[i] != b->d[i]) return a->d[i] < b->d[i] ? -1 : 1;
    return 0;
}
static int lc_cmp(lean_object *x, lean_object *y, bool is_int) {
    lc_num a, b;
    lc_read(&a, x, is_int);
    lc_read(&b, y, is_int);
    if (a.neg != b.neg) return a.neg ? -1 : 1;
    return a.neg ? lc_cmp_abs(&b, &a) : lc_cmp_abs(&a, &b);
}

static lc_big *lc_add_num(lc_num const *a, lc_num const *b, bool flip) {
    bool neg = b->neg != flip;
    if (a->neg == neg) {
        size_t n = (a->n > b->n ? a->n : b->n) + 1;
        lc_big *r = lc_big_alloc(n);
        uint64_t c = 0;
        for (size_t i = 0; i < n; i++) {
            c += (uint64_t)(i < a->n ? a->d[i] : 0) + (i < b->n ? b->d[i] : 0);
            r->d[i] = (uint32_t)c;
            c >>= 32;
        }
        r->neg = a->neg;
        return r;
    }
    bool less = lc_cmp_abs(a, b) < 0;
    lc_num const *x = less ? b : a, *y = less ? a : b;
    lc_big *r = lc_big_alloc(x->n);
    int64_t c = 0;
    for (size_t i = 0; i < x->n; i++) {
        c += (int64_t)x->d[i] - (i < y->n ? y->d[i] : 0);
        r->d[i] = (uint32_t)c;
        c >>= 32;
    }
    r->neg = less ? neg : a->neg;
    return r;
}
static lc_big *lc_mul_num(lc_num const *a, lc_num const *b) {
    lc_big *r = lc_big_alloc(a->n + b->n);
    for (size_t i = 0; i < a->n; i++) {
        uint64_t c = 0;
        for (size_t j = 0; j < b->n; j++) {
            c += (uint64_t)a->d[i] * b->d[j] + r->d[i + j];
            r->d[i + j] = (uint32_t)c;
            c >>= 32;
        }
        r->d[i + b->n] = (uint32_t)c;
    }
    r->neg = a->neg != b->neg;
    return r;
}

// Rounds to zero. The remainder has the sign of `a`. Knuth's algorithm D. `b` is not 0.
static void lc_divmod(lc_num const *a, lc_num const *b, lc_big **quot, lc_big **rem) {
    size_t n = b->n, m = a->n;
    lc_big *q = lc_big_alloc(m >= n ? m - n + 1 : 0), *r = lc_big_alloc(m + 1);
    q->neg = a->neg != b->neg;
    r->neg = a->neg;
    memcpy(r->d, a->d, m * 4);
    if (m >= n && n == 1) {
        uint64_t c = 0;
        for (size_t i = m; i-- > 0;) {
            c = c << 32 | a->d[i];
            q->d[i] = (uint32_t)(c / b->d[0]);
            c %= b->d[0];
            r->d[i] = 0;
        }
        r->d[0] = (uint32_t)c;
    } else if (m >= n) {
        unsigned s = __builtin_clz(b->d[n - 1]);
        lc_big *v = lc_big_alloc(n);
        for (size_t i = n; i-- > 0;)
            v->d[i] = (uint32_t)(((uint64_t)b->d[i] << 32 | (i ? b->d[i - 1] : 0)) << s >> 32);
        for (size_t i = m + 1; i-- > 0;)
            r->d[i] = (uint32_t)(((uint64_t)r->d[i] << 32 | (i ? r->d[i - 1] : 0)) << s >> 32);
        for (size_t j = m - n + 1; j-- > 0;) {
            uint64_t top = (uint64_t)r->d[j + n] << 32 | r->d[j + n - 1];
            uint64_t qh = top / v->d[n - 1], rh = top % v->d[n - 1];
            while (qh >> 32 || qh * v->d[n - 2] > (rh << 32 | r->d[j + n - 2])) {
                qh--;
                rh += v->d[n - 1];
                if (rh >> 32) break;
            }
            uint64_t carry = 0;
            int64_t borrow = 0;
            for (size_t i = 0; i < n; i++) {
                carry += qh * v->d[i];
                borrow += (int64_t)r->d[i + j] - (uint32_t)carry;
                r->d[i + j] = (uint32_t)borrow;
                borrow >>= 32;
                carry >>= 32;
            }
            borrow += (int64_t)r->d[j + n] - (int64_t)carry;
            r->d[j + n] = (uint32_t)borrow;
            if (borrow < 0) {
                qh--;
                uint64_t c = 0;
                for (size_t i = 0; i < n; i++) {
                    c += (uint64_t)r->d[i + j] + v->d[i];
                    r->d[i + j] = (uint32_t)c;
                    c >>= 32;
                }
                r->d[j + n] += (uint32_t)c;
            }
            q->d[j] = (uint32_t)qh;
        }
        for (size_t i = 0; i <= m; i++)
            r->d[i] = (uint32_t)(((uint64_t)(i < m ? r->d[i + 1] : 0) << 32 | r->d[i]) >> s);
        lean_free_object((lean_object *)v);
    }
    *quot = q;
    *rem = r;
}

typedef enum { LC_DIV, LC_MOD, LC_EDIV, LC_EMOD } lc_division;
static lean_object *lc_divide(lean_object *x, lean_object *y, lc_division what, bool is_int) {
    lc_num a, b, one;
    lc_read(&a, x, is_int);
    lc_read(&b, y, is_int);
    bool mod = what == LC_MOD || what == LC_EMOD;
    if (b.n == 0) {
        if (!mod) return lean_box(0);
        lean_inc(x);
        return x;
    }
    lc_big *q, *r;
    lc_divmod(&a, &b, &q, &r);
    lc_big *keep = mod ? r : q, *drop = mod ? q : r;
    bool below = false;
    for (size_t i = 0; i < r->n; i++) below |= r->d[i] != 0;
    below = below && r->neg && (what == LC_EDIV || what == LC_EMOD);
    lean_free_object((lean_object *)drop);
    if (below) { // The remainder is not to be negative.
        while (keep->n && !keep->d[keep->n - 1]) keep->n--;
        lc_num k = {keep->n ? keep->neg : false, keep->n, keep->d, {0, 0}};
        lc_small(&one, 1, false);
        lc_big *fixed = mod ? lc_add_num(&k, &b, b.neg) : lc_add_num(&k, &one, !b.neg);
        lean_free_object((lean_object *)keep);
        keep = fixed;
    }
    return lc_done(keep, is_int);
}

static lean_object *lc_add(lean_object *x, lean_object *y, bool flip, bool is_int) {
    lc_num a, b;
    lc_read(&a, x, is_int);
    lc_read(&b, y, is_int);
    lc_big *r = lc_add_num(&a, &b, flip);
    if (!is_int && r->neg) r->n = 0; // Subtraction of natural numbers stops at 0.
    return lc_done(r, is_int);
}
static lean_object *lc_mul(lean_object *x, lean_object *y, bool is_int) {
    lc_num a, b;
    lc_read(&a, x, is_int);
    lc_read(&b, y, is_int);
    return lc_done(lc_mul_num(&a, &b), is_int);
}

lean_object *lean_nat_big_succ(lean_object *a) { return lc_add(a, lean_box(1), false, false); }
lean_object *lean_nat_big_add(lean_object *a, lean_object *b) { return lc_add(a, b, false, false); }
lean_object *lean_nat_big_sub(lean_object *a, lean_object *b) { return lc_add(a, b, true, false); }
lean_object *lean_nat_big_mul(lean_object *a, lean_object *b) { return lc_mul(a, b, false); }
lean_object *lean_nat_overflow_mul(size_t a, size_t b) { return lc_mul(lean_box(a), lean_box(b), false); }
lean_object *lean_nat_big_div(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_DIV, false); }
lean_object *lean_nat_big_div_exact(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_DIV, false); }
lean_object *lean_nat_big_mod(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_MOD, false); }
bool lean_nat_big_eq(lean_object *a, lean_object *b) { return lc_cmp(a, b, false) == 0; }
bool lean_nat_big_le(lean_object *a, lean_object *b) { return lc_cmp(a, b, false) <= 0; }
bool lean_nat_big_lt(lean_object *a, lean_object *b) { return lc_cmp(a, b, false) < 0; }

lean_object *lean_int_big_neg(lean_object *a) { return lc_add(lean_box(0), a, true, true); }
lean_object *lean_int_big_add(lean_object *a, lean_object *b) { return lc_add(a, b, false, true); }
lean_object *lean_int_big_sub(lean_object *a, lean_object *b) { return lc_add(a, b, true, true); }
lean_object *lean_int_big_mul(lean_object *a, lean_object *b) { return lc_mul(a, b, true); }
lean_object *lean_int_big_div(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_DIV, true); }
lean_object *lean_int_big_div_exact(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_DIV, true); }
lean_object *lean_int_big_mod(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_MOD, true); }
lean_object *lean_int_big_ediv(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_EDIV, true); }
lean_object *lean_int_big_emod(lean_object *a, lean_object *b) { return lc_divide(a, b, LC_EMOD, true); }
bool lean_int_big_eq(lean_object *a, lean_object *b) { return lc_cmp(a, b, true) == 0; }
bool lean_int_big_le(lean_object *a, lean_object *b) { return lc_cmp(a, b, true) <= 0; }
bool lean_int_big_lt(lean_object *a, lean_object *b) { return lc_cmp(a, b, true) < 0; }
bool lean_int_big_nonneg(lean_object *a) { return !((lc_big *)a)->neg; }

lean_object *lean_big_usize_to_nat(size_t n) { return lc_from(n, false, false); }
lean_object *lean_big_uint64_to_nat(uint64_t n) { return lc_from(n, false, false); }
lean_object *lean_big_size_t_to_int(size_t n) { return lc_from(n, false, true); }
lean_object *lean_big_int64_to_int(int64_t n) { return lc_from(n < 0 ? -(uint64_t)n : (uint64_t)n, n < 0, true); }
lean_object *lean_big_int_to_int(int n) { return lean_big_int64_to_int(n); }
lean_object *lean_big_int_to_nat(lean_object *a) {
    lean_object *r = lc_add(a, lean_box(0), false, false);
    lean_dec(a);
    return r;
}

static uint64_t lc_low(lean_object *a) {
    lc_big *b = (lc_big *)a;
    uint64_t v = (b->n > 0 ? b->d[0] : 0) | (uint64_t)(b->n > 1 ? b->d[1] : 0) << 32;
    return b->neg ? -v : v;
}
uint8_t lean_uint8_of_big_nat(lean_object *a) { return lc_low(a); }
uint16_t lean_uint16_of_big_nat(lean_object *a) { return lc_low(a); }
uint32_t lean_uint32_of_big_nat(lean_object *a) { return lc_low(a); }
uint64_t lean_uint64_of_big_nat(lean_object *a) { return lc_low(a); }
size_t lean_usize_of_big_nat(lean_object *a) { return lc_low(a); }
int8_t lean_int8_of_big_int(lean_object *a) { return lc_low(a); }
int16_t lean_int16_of_big_int(lean_object *a) { return lc_low(a); }
int32_t lean_int32_of_big_int(lean_object *a) { return lc_low(a); }
int64_t lean_int64_of_big_int(lean_object *a) { return lc_low(a); }
ptrdiff_t lean_isize_of_big_int(lean_object *a) { return lc_low(a); }
uint64_t lean_nat_big_hash(lean_object *a) { return lc_hash(((lc_big *)a)->d, ((lc_big *)a)->n * 4, 11); }

lean_object *lean_cstr_to_nat(char const *s) {
    lean_object *r = lean_box(0);
    for (; *s; s++) {
        lean_object *ten = lean_nat_mul(r, lean_box(10));
        lean_dec(r);
        r = lean_nat_add(ten, lean_box(*s - '0'));
        lean_dec(ten);
    }
    return r;
}
lean_object *lean_cstr_to_int(char const *s) {
    lean_object *n = lean_nat_to_int(lean_cstr_to_nat(s + (*s == '-')));
    if (*s != '-') return n;
    lean_object *r = lean_int_neg(n);
    lean_dec(n);
    return r;
}

static lean_object *lc_bits(lean_object *x, lean_object *y, int op) {
    lc_num a, b;
    lc_read(&a, x, false);
    lc_read(&b, y, false);
    size_t n = a.n > b.n ? a.n : b.n;
    lc_big *r = lc_big_alloc(n);
    for (size_t i = 0; i < n; i++) {
        uint32_t p = i < a.n ? a.d[i] : 0, q = i < b.n ? b.d[i] : 0;
        r->d[i] = op == 0 ? p & q : op == 1 ? p | q : p ^ q;
    }
    return lc_done(r, false);
}
lean_object *lean_nat_big_land(lean_object *a, lean_object *b) { return lc_bits(a, b, 0); }
lean_object *lean_nat_big_lor(lean_object *a, lean_object *b) { return lc_bits(a, b, 1); }
lean_object *lean_nat_big_xor(lean_object *a, lean_object *b) { return lc_bits(a, b, 2); }

lean_object *lean_nat_big_shiftl(lean_object *x, lean_object *y) {
    if (!lean_is_scalar(y) || lean_unbox(y) > UINT_MAX) lean_internal_panic("Nat.shiftl exponent is too big");
    size_t s = lean_unbox(y);
    lc_num a;
    lc_read(&a, x, false);
    lc_big *r = lc_big_alloc(a.n + s / 32 + 1);
    for (size_t i = 0; i < a.n; i++) {
        uint64_t v = (uint64_t)a.d[i] << s % 32;
        r->d[i + s / 32] |= (uint32_t)v;
        r->d[i + s / 32 + 1] = (uint32_t)(v >> 32);
    }
    return lc_done(r, false);
}
lean_object *lean_nat_big_shiftr(lean_object *x, lean_object *y) {
    lc_num a;
    lc_read(&a, x, false);
    if (!lean_is_scalar(y) || lean_unbox(y) / 32 >= a.n) return lean_box(0);
    size_t s = lean_unbox(y), k = s / 32;
    lc_big *r = lc_big_alloc(a.n - k);
    for (size_t i = k; i < a.n; i++)
        r->d[i - k] = (uint32_t)(((uint64_t)(i + 1 < a.n ? a.d[i + 1] : 0) << 32 | a.d[i]) >> s % 32);
    return lc_done(r, false);
}

// b ^ e, and its remainder by m after each step if there is one.
static lean_object *lc_pow(lean_object *b, lean_object *e, lean_object *m) {
    lc_num bits;
    lc_read(&bits, e, false);
    lean_object *r = m ? lean_nat_mod(lean_box(1), m) : lean_box(1);
    for (size_t i = bits.n * 32; i-- > 0;) {
        for (int k = 0; k < 2; k++) {
            if (k == 1 && !(bits.d[i / 32] >> i % 32 & 1)) break;
            lean_object *t = lean_nat_mul(r, k ? b : r);
            lean_dec(r);
            r = t;
            if (m) {
                r = lean_nat_mod(t, m);
                lean_dec(t);
            }
        }
    }
    return r;
}
lean_object *lean_nat_pow(lean_object *b, lean_object *e) {
    bool small = lean_is_scalar(b) && lean_unbox(b) <= 1;
    if (!small && (!lean_is_scalar(e) || lean_unbox(e) > UINT_MAX)) lean_internal_panic("Nat.pow exponent is too big");
    return lc_pow(b, e, 0);
}
lean_object *lean_nat_powmod(lean_object *b, lean_object *e, lean_object *m) {
    return m == lean_box(0) ? lean_nat_pow(b, e) : lc_pow(b, e, m);
}
lean_object *lean_nat_gcd(lean_object *a, lean_object *b) {
    lean_inc(a);
    lean_inc(b);
    while (b != lean_box(0)) {
        lean_object *r = lean_nat_mod(a, b);
        lean_dec(a);
        a = b;
        b = r;
    }
    return a;
}
lean_object *lean_nat_extended_gcd_fallback(lean_object *a, lean_object *b);
lean_object *lean_nat_extended_gcd(lean_object *a, lean_object *b) {
    lean_inc(a);
    lean_inc(b);
    return lean_nat_extended_gcd_fallback(a, b);
}
lean_object *lean_nat_log2(lean_object *x) {
    lc_num a;
    lc_read(&a, x, false);
    return lean_box(a.n ? a.n * 32 - 1 - __builtin_clz(a.d[a.n - 1]) : 0);
}
static lean_object *lc_trailing_zeros(lean_object *x, bool is_int) {
    lc_num a;
    lc_read(&a, x, is_int);
    for (size_t i = 0; i < a.n; i++)
        if (a.d[i]) return lean_box(i * 32 + __builtin_ctz(a.d[i]));
    return lean_box(0);
}
lean_object *lean_nat_trailing_zeros(lean_object *a) { return lc_trailing_zeros(a, false); }
lean_object *lean_int_trailing_zeros(lean_object *a) { return lc_trailing_zeros(a, true); }

// ---------------------------------------------------------------------------------------------------
// Floating-point numbers

lean_object *lean_float_to_string(double a) {
    char s[400];
    snprintf(s, sizeof s, "%f", a);
    return lean_mk_ascii_string_unchecked(isnan(a) ? "NaN" : s);
}
lean_object *lean_float32_to_string(float a) { return lean_float_to_string(a); }
uint8_t lean_float_isnan(double a) { return isnan(a) != 0; }
uint8_t lean_float_isfinite(double a) { return isfinite(a) != 0; }
uint8_t lean_float_isinf(double a) { return isinf(a) != 0; }
uint8_t lean_float32_isnan(float a) { return isnan(a) != 0; }
uint8_t lean_float32_isfinite(float a) { return isfinite(a) != 0; }
uint8_t lean_float32_isinf(float a) { return isinf(a) != 0; }
double lean_float_of_bits(uint64_t u) {
    double d;
    memcpy(&d, &u, 8);
    return d;
}
uint64_t lean_float_to_bits(double d) {
    uint64_t u;
    memcpy(&u, &d, 8);
    return isnan(d) ? 0x7ff8000000000000ULL : u;
}
float lean_float32_of_bits(uint32_t u) {
    float d;
    memcpy(&d, &u, 4);
    return d;
}
uint32_t lean_float32_to_bits(float d) {
    uint32_t u;
    memcpy(&u, &d, 4);
    return isnan(d) ? 0x7fc00000U : u;
}
double lean_float_scaleb(double a, lean_object *b) {
    if (lean_is_scalar(b)) return scalbn(a, lean_scalar_to_int(b));
    return a == 0 || ((lc_big *)b)->neg ? 0 : a * (1.0 / 0.0);
}
float lean_float32_scaleb(float a, lean_object *b) {
    if (lean_is_scalar(b)) return scalbnf(a, lean_scalar_to_int(b));
    return a == 0 || ((lc_big *)b)->neg ? 0 : a * (1.0f / 0.0f);
}
lean_object *lean_float_frexp(double a) {
    int e;
    lean_object *r = lean_alloc_ctor(0, 2, 0);
    lean_ctor_set(r, 0, lean_box_float(frexp(a, &e)));
    lean_ctor_set(r, 1, isfinite(a) ? lean_int_to_int(e) : lean_box(0));
    return r;
}

// ---------------------------------------------------------------------------------------------------
// What the code between LeetCode's function and the solution uses

int64_t lc_int(lean_object *a) { return lean_is_scalar(a) ? lean_scalar_to_int64(a) : (int64_t)lc_low(a); }

char *lc_str(lean_object *s) {
    char *r = malloc(lean_string_size(s));
    memcpy(r, lean_string_cstr(s), lean_string_size(s));
    return r;
}

lean_object *lc_list_in(struct ListNode *l) {
    lean_object *first = lean_box(0), *last = 0;
    // `seen` moves up to `l` each time that the way from there has doubled.
    struct ListNode *seen = 0;
    for (size_t n = 1; l; l = l->next, n++) {
        if (l == seen) lean_internal_panic("leanleet: the list goes round, which a Lean list cannot do");
        if (!(n & (n - 1))) seen = l;
        lean_object *c = lean_alloc_ctor(1, 2, 0);
        lean_ctor_set(c, 0, lean_int64_to_int(l->val));
        lean_ctor_set(c, 1, lean_box(0));
        if (last) lean_ctor_set(last, 1, c);
        else first = c;
        last = c;
    }
    return first;
}
struct ListNode *lc_list_out(lean_object *l) {
    struct ListNode *first = 0, **to = &first;
    for (; !lean_is_scalar(l); l = lean_ctor_get(l, 1)) {
        *to = malloc(sizeof(struct ListNode));
        (*to)->val = lc_int(lean_ctor_get(l, 0));
        (*to)->next = 0;
        to = &(*to)->next;
    }
    return first;
}
lean_object *lc_tree_in(struct TreeNode *t) {
    if (!t) return lean_box(0);
    lean_object *r = lean_alloc_ctor(1, 3, 0);
    lean_ctor_set(r, 0, lean_int64_to_int(t->val));
    lean_ctor_set(r, 1, lc_tree_in(t->left));
    lean_ctor_set(r, 2, lc_tree_in(t->right));
    return r;
}
struct TreeNode *lc_tree_out(lean_object *t) {
    if (lean_is_scalar(t)) return 0;
    struct TreeNode *r = malloc(sizeof(struct TreeNode));
    r->val = lc_int(lean_ctor_get(t, 0));
    r->left = lc_tree_out(lean_ctor_get(t, 1));
    r->right = lc_tree_out(lean_ctor_get(t, 2));
    return r;
}
// The node that LeetCode has with the value of another.
struct TreeNode *lc_tree_find(struct TreeNode *t, lean_object *o) {
    if (!t || lean_is_scalar(o)) return 0;
    if (t->val == lc_int(lean_ctor_get(o, 0))) return t;
    struct TreeNode *l = lc_tree_find(t->left, o);
    return l ? l : lc_tree_find(t->right, o);
}

// The nodes of a graph, each at its place, and a hash table of the places plus one.
static void **lc_places;
static size_t lc_places_n, lc_slots_n;
static size_t *lc_slots;

static size_t *lc_slot(void *p) {
    size_t i = (size_t)((uint64_t)(size_t)p * 0x9e3779b97f4a7c15u >> 20) & (lc_slots_n - 1);
    while (lc_slots[i] && lc_places[lc_slots[i] - 1] != p) i = (i + 1) & (lc_slots_n - 1);
    return lc_slots + i;
}
void lc_places_start(void) {
    lc_places_n = 0;
    free(lc_slots);
    lc_slots_n = 64;
    lc_slots = calloc(lc_slots_n, sizeof(size_t));
    lc_places = realloc(lc_places, lc_slots_n / 2 * sizeof(void *));
    if (!lc_slots || !lc_places) lean_internal_panic_out_of_memory();
}
size_t lc_place(void *p) {
    size_t *s = lc_slot(p);
    if (*s) return *s - 1;
    lc_places[lc_places_n] = p;
    *s = ++lc_places_n;
    if (lc_places_n == lc_slots_n / 2) {
        lc_slots_n *= 2;
        free(lc_slots);
        lc_slots = calloc(lc_slots_n, sizeof(size_t));
        lc_places = realloc(lc_places, lc_slots_n / 2 * sizeof(void *));
        if (!lc_slots || !lc_places) lean_internal_panic_out_of_memory();
        for (size_t i = 0; i < lc_places_n; i++) *lc_slot(lc_places[i]) = i + 1;
    }
    return lc_places_n - 1;
}
lean_object *lc_pointer(void *p) {
    if (!p) return lean_box(0);
    lean_object *r = lean_alloc_ctor(1, 1, 0);
    lean_ctor_set(r, 0, lean_usize_to_nat(lc_place(p)));
    return r;
}
// The place in an `Option Nat`, or `n` if there is none below that.
size_t lc_index(lean_object *o, size_t n) {
    if (lean_is_scalar(o)) return n;
    lean_object *i = lean_ctor_get(o, 0);
    return lean_is_scalar(i) && lean_unbox(i) < n ? lean_unbox(i) : n;
}
void *lc_pointer_out(lean_object *o) {
    size_t i = lc_index(o, lc_places_n);
    return i < lc_places_n ? lc_places[i] : 0;
}
lean_object *lc_pair(lean_object *a, lean_object *b) {
    lean_object *r = lean_alloc_ctor(0, 2, 0);
    lean_ctor_set(r, 0, a);
    lean_ctor_set(r, 1, b);
    return r;
}
