int main(void) {
    struct ListNode *l[] = {list(3, (int[]){1, 4, 5}), list(3, (int[]){1, 3, 4}), 0, list(2, (int[]){-2, 6})};
    struct ListNode *r = mergeKLists(l, 4);
    int want[] = {-2, 1, 1, 3, 4, 4, 5, 6};
    for (int i = 0; i < LEN(want); i++, r = r->next) CHECK(r && r->val == want[i]);
    CHECK(!r && !mergeKLists(0, 0));
    // A list this long must not overflow the stack, not even when it is freed.
    int n = 200000, *a = malloc(n * sizeof(int));
    for (int i = 0; i < n; i++) a[i] = n - i;
    struct ListNode *big = list(n, a);
    r = mergeKLists(&big, 1);
    for (int i = 1; i <= n; i++, r = r->next) CHECK(r->val == i);
    CHECK(!r);
}
