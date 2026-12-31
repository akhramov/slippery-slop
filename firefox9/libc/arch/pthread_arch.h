/* The kernel neither keeps FS base nor lets programs set it. What each process has to itself is its
   first stack, at the same address in all of them, so the thread pointer is there. */
extern __attribute__((__visibility__("hidden"))) uintptr_t *__p9_private;

static inline uintptr_t __get_tp()
{
	return __p9_private[0];
}

#define MC_PC gregs[REG_RIP]
