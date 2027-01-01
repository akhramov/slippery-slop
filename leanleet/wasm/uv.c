#include <uv.h>
#include <string.h>
#include <sys/stat.h>
#include <errno.h>
void uv_fs_req_cleanup(uv_fs_t *r) {}
const char *uv_strerror(int e) { return strerror(-e); }
int uv_os_tmpdir(char *b, size_t *n) { return UV_ENOSYS; }
static int st(uv_fs_t *r, int k, struct stat *s) {
  if (k) return r->result = -errno;
  memset(&r->statbuf, 0, sizeof r->statbuf);
  r->statbuf.st_mode = s->st_mode; r->statbuf.st_size = s->st_size;
  r->statbuf.st_mtim.tv_sec = s->st_mtim.tv_sec; r->ptr = &r->statbuf;
  return r->result = 0;
}
int uv_fs_stat(uv_loop_t *l, uv_fs_t *r, const char *p, uv_fs_cb c) { struct stat s; int k = stat(p, &s); return st(r, k, &s); }
int uv_fs_lstat(uv_loop_t *l, uv_fs_t *r, const char *p, uv_fs_cb c) { struct stat s; int k = lstat(p, &s); return st(r, k, &s); }
int uv_fs_unlink(uv_loop_t *l, uv_fs_t *r, const char *p, uv_fs_cb c) { return UV_ENOSYS; }
int uv_fs_mkstemp(uv_loop_t *l, uv_fs_t *r, const char *p, uv_fs_cb c) { return UV_ENOSYS; }
int uv_fs_mkdtemp(uv_loop_t *l, uv_fs_t *r, const char *p, uv_fs_cb c) { return UV_ENOSYS; }
int uv_fs_link(uv_loop_t *l, uv_fs_t *r, const char *p, const char *q, uv_fs_cb c) { return UV_ENOSYS; }
