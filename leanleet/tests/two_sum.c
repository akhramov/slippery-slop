#include <time.h>
static void check(int *a, int n, int target, int i, int j) {
    int size, *r = twoSum(a, n, target, &size);
    CHECK(size == 2 && r[0] == i && r[1] == j);
    free(r);
}
int main(void) {
    check((int[]){2, 7, 11, 15}, 4, 9, 0, 1);
    check((int[]){3, 3}, 2, 6, 0, 1);
    check((int[]){1000000000, 5, -7, 1000000000}, 4, 2000000000, 0, 3);
    check((int[]){-1000000000, -1000000000}, 2, -2000000000, 0, 1);
    int n = 100000, *a = malloc(n * sizeof(int));
    for (int i = 0; i < n; i++) a[i] = 3 * i;
    a[n - 1] = 1000000000;
    clock_t start = clock();
    check(a, n, 1000000000 + 3 * (n - 2), n - 2, n - 1);
    CHECK(clock() - start < CLOCKS_PER_SEC / 2);
    free(a);
}
