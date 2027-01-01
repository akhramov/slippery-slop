int main(void) {
    struct ListNode *c = list(3, (int[]){8, 4, 5}), *a = list(2, (int[]){4, 1}), *b = list(3, (int[]){5, 6, 1});
    CHECK(!getIntersectionNode(a, b));
    CHECK(!getIntersectionNode(a, 0));
    a->next->next = c;
    b->next->next->next = c;
    CHECK(getIntersectionNode(a, b) == c);
    CHECK(getIntersectionNode(c, b) == c);
}
