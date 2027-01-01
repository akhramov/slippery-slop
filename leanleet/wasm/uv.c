// The little that Lean needs of libuv in a browser.

#include <errno.h>
#include <lean/lean.h>
#include <string.h>
#include <sys/stat.h>
#include <uv.h>

const char *uv_strerror(int error) { return strerror(-error); }

static int finish(uv_fs_t *request, int error, const struct stat *s) {
  if (error) return request->result = -errno;
  memset(&request->statbuf, 0, sizeof request->statbuf);
  request->statbuf.st_mode = s->st_mode;
  request->statbuf.st_size = s->st_size;
  request->statbuf.st_mtim.tv_sec = s->st_mtim.tv_sec;
  request->ptr = &request->statbuf;
  return request->result = 0;
}

int uv_fs_stat(uv_loop_t *loop, uv_fs_t *request, const char *path, uv_fs_cb done) {
  struct stat s;
  int error = stat(path, &s);
  return finish(request, error, &s);
}

int uv_fs_lstat(uv_loop_t *loop, uv_fs_t *request, const char *path, uv_fs_cb done) {
  struct stat s;
  int error = lstat(path, &s);
  return finish(request, error, &s);
}

void uv_fs_req_cleanup(uv_fs_t *request) {}

// Nothing here makes temporary files or links.
int uv_os_tmpdir(char *buffer, size_t *size) { return UV_ENOSYS; }
int uv_fs_unlink(uv_loop_t *loop, uv_fs_t *request, const char *path, uv_fs_cb done) { return UV_ENOSYS; }
int uv_fs_mkstemp(uv_loop_t *loop, uv_fs_t *request, const char *path, uv_fs_cb done) { return UV_ENOSYS; }
int uv_fs_mkdtemp(uv_loop_t *loop, uv_fs_t *request, const char *path, uv_fs_cb done) { return UV_ENOSYS; }
int uv_fs_link(uv_loop_t *loop, uv_fs_t *request, const char *from, const char *to, uv_fs_cb done) {
  return UV_ENOSYS;
}

// There is no network either. Lean's library refers to these, but nothing calls them.
#define NO_NETWORK(name) \
  lean_object *name(lean_object *o) { __builtin_trap(); }
NO_NETWORK(lean_uv_udp_wait_readable)
NO_NETWORK(lean_uv_udp_cancel_recv)
NO_NETWORK(lean_uv_tcp_try_accept)
NO_NETWORK(lean_uv_tcp_wait_readable)
NO_NETWORK(lean_uv_tcp_cancel_recv)
