int main(void) {
    reorderList(0);
    struct ListNode *l = list(5, (int[]){1, 2, 3, 4, 5});
    reorderList(l);
    int want[] = {1, 5, 2, 4, 3};
    for (int i = 0; i < 5; i++, l = l->next) CHECK(l && l->val == want[i]);
    CHECK(!l);
}
