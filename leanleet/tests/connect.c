int main(void) {
    struct Node a[7];
    for (int i = 0; i < 7; i++) a[i] = (struct Node){i, i < 3 ? a + 2 * i + 1 : 0, i < 3 ? a + 2 * i + 2 : 0, 0};
    struct Node *r = connect(a);
    CHECK(!r->next && r->left->next == r->right && !r->right->next);
    struct Node *x = r->left->left;
    for (int i = 3; i < 7; i++, x = x->next) CHECK(x->val == i);
    CHECK(!x);
    CHECK(!connect(0));
}
