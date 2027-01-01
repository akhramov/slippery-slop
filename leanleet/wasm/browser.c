// What load.js calls. Both functions take text that it has put in memory with malloc.

#include <emscripten.h>
#include <lean/lean.h>
#include <stdlib.h>
#include <string.h>

void lean_initialize(void);
void lean_io_mark_end_initialization(void);
void lean_init_task_manager(void);
lean_object *initialize_Leanleet_Inside(uint8_t builtin);
lean_object *leanleet_new(lean_object *library, lean_object *modules, lean_object *progress);
lean_object *leanleet_answer(lean_object *inside, lean_object *request);

static lean_object *inside;

// Gives what an IO action gave, or NULL after showing its error.
static lean_object *value(lean_object *result) {
  if (!lean_io_result_is_ok(result)) {
    lean_io_result_show_error(result);
    lean_dec(result);
    return NULL;
  }
  return lean_io_result_take_value(result);
}

EMSCRIPTEN_KEEPALIVE int start(const char *library, const char *modules, const char *progress) {
  lean_initialize();
  if (!value(initialize_Leanleet_Inside(1))) return 1;
  lean_io_mark_end_initialization();
  lean_init_task_manager();
  inside = value(leanleet_new(lean_mk_string(library), lean_mk_string(modules), lean_mk_string(progress)));
  return !inside;
}

EMSCRIPTEN_KEEPALIVE char *answer(const char *request) {
  lean_inc(inside);
  lean_object *text = value(leanleet_answer(inside, lean_mk_string(request)));
  if (!text) return NULL;
  char *copy = strdup(lean_string_cstr(text));
  lean_dec(text);
  return copy;
}
