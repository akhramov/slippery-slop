enum { N = 1000 };
int main(void) {
    static struct Node a[N];
    for (int i = 0; i < N; i++) a[i] = (struct Node){i, i + 1 < N ? a + i + 1 : 0, i % 3 ? a + i * 7 % N : 0};
    struct Node *b = copyRandomList(a), *at[N], *x = b;
    for (int i = 0; i < N; i++, x = x->next) at[i] = x;
    CHECK(!x);
    for (int i = 0; i < N; i++) {
        CHECK(at[i] != a + i && at[i]->val == i);
        CHECK(at[i]->random == (i % 3 ? at[i * 7 % N] : 0));
    }
    CHECK(!copyRandomList(0));
}
