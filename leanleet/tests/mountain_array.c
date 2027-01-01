struct MountainArray {
    int n, *a, calls;
};
int get(MountainArray *m, int i) {
    CHECK(i >= 0 && i < m->n);
    m->calls++;
    return m->a[i];
}
int length(MountainArray *m) { return m->n; }
int main(void) {
    int a[] = {1, 2, 3, 4, 5, 3, 1}, want[] = {-1, 0, 1, 2, 3, 4, -1};
    for (int t = 0; t < LEN(want); t++) {
        MountainArray m = {LEN(a), a, 0};
        CHECK(findInMountainArray(t, &m) == want[t]);
    }
    enum { N = 10000 };
    static int b[N];
    for (int i = 0; i < N; i++) b[i] = i < 7000 ? i : 13999 - i - 1;
    for (int t = 0; t < 7000; t += 13) {
        MountainArray m = {N, b, 0};
        CHECK(findInMountainArray(t, &m) == t);
        CHECK(m.calls <= 100);
    }
}
