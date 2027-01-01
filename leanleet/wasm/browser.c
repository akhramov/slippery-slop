#include <emscripten.h>
#include <lean/lean.h>
#include <stdlib.h>
#include <string.h>
void lean_initialize(void); void lean_io_mark_end_initialization(void); void lean_init_task_manager(void);
lean_object *initialize_Leanleet_Inside(uint8_t);
lean_object *leanleet_new(lean_object *, lean_object *);
lean_object *leanleet_answer(lean_object *, lean_object *);
static lean_object *inside;
static char *value(lean_object *r) {
  if (lean_io_result_is_ok(r)) { char *s = strdup(lean_string_cstr(lean_io_result_get_value(r))); lean_dec(r); return s; }
  lean_io_result_show_error(r); return NULL;
}
EMSCRIPTEN_KEEPALIVE int start(const char *library, const char *modules) {
  lean_initialize();
  lean_object *r = initialize_Leanleet_Inside(1);
  if (!lean_io_result_is_ok(r)) { lean_io_result_show_error(r); return 1; }
  lean_io_mark_end_initialization(); lean_init_task_manager();
  r = leanleet_new(lean_mk_string(library), lean_mk_string(modules));
  if (!lean_io_result_is_ok(r)) { lean_io_result_show_error(r); return 1; }
  inside = lean_io_result_get_value(r); lean_inc(inside); lean_mark_persistent(inside);
  return 0;
}
EMSCRIPTEN_KEEPALIVE char *answer(const char *request) { lean_inc(inside); return value(leanleet_answer(inside, lean_mk_string(request))); }
