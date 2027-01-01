int main(void) {
    int a[] = {0, 0, 1, 1, 1, 2, 2, 3, 3, 4};
    CHECK(removeDuplicates(a, LEN(a)) == 5);
    for (int i = 0; i < 5; i++) CHECK(a[i] == i);
    CHECK(removeDuplicates(a, 0) == 0);
}
