// The argument is a program that prints what Lean's own runtime makes of the same.
#include <malloc.h>
int main(int argc, char **argv) {
    for (int seed = 1; seed <= 8; seed++) {
        char cmd[4096];
        snprintf(cmd, sizeof cmd, "%s %d 400", argv[1], seed);
        FILE *f = popen(cmd, "r");
        char *s = numbers(seed, 400), *want = malloc(1 << 26);
        size_t n = fread(want, 1, 1 << 26, f), m = strlen(s), i = 0;
        CHECK(pclose(f) == 0 && n > 100000);
        while (i < n && i < m && s[i] == want[i]) i++;
        if (i < n || i < m) {
            size_t from = i;
            while (from > 0 && s[from - 1] != '\n') from--;
            printf("seed %d, at %zu of %zu and %zu:\n%.*s\n", seed, i, m, n, (int)(i - from) + 80, s + from);
            printf("is to be:\n%.*s\n", (int)(i - from) + 80, want + from);
            return 1;
        }
        free(s);
        free(want);
    }
    // Once its constants are there, it must free all that it allocates.
    free(numbers(1, 50));
    size_t before = mallinfo2().uordblks;
    for (int i = 0; i < 20; i++) free(numbers(1, 50));
    CHECK(!LEANLEET_PLAIN_MALLOC || mallinfo2().uordblks == before);
}
