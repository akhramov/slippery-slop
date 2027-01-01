int main(void) {
    struct ListNode *l = list(6, (int[]){1, 1, 2, 1, 1, 3});
    CHECK(!detectCycle(l));
    CHECK(!detectCycle(0));
    l->next->next->next->next->next->next = l->next->next;
    CHECK(detectCycle(l) == l->next->next);
    struct ListNode *self = list(1, (int[]){1});
    self->next = self;
    CHECK(detectCycle(self) == self);
}
