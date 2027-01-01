int main(void) {
    int a[] = {1, 2, 3}, b[] = {4, 5, 6}, c[] = {7, 8, 9};
    int *m[] = {a, b, c}, cols[] = {3, 3, 3};
    rotate(m, 3, cols);
    int want[] = {7, 4, 1, 8, 5, 2, 9, 6, 3};
    for (int i = 0; i < 9; i++) CHECK(m[i / 3][i % 3] == want[i]);
}
