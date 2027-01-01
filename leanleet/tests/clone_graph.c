int main(void) {
    // Each of four next to two others, in a ring, and one of them next to itself.
    struct Node a[4], *links[4][3];
    for (int i = 0; i < 4; i++) {
        links[i][0] = a + (i + 1) % 4;
        links[i][1] = a + (i + 3) % 4;
        links[i][2] = a + i;
        a[i] = (struct Node){i + 1, i == 2 ? 3 : 2, links[i]};
    }
    struct Node *b = cloneGraph(a), *x = b;
    for (int i = 0; i < 4; i++, x = x->neighbors[0]) {
        CHECK(x->val == i + 1 && x != a + i && x->numNeighbors == a[i].numNeighbors);
        CHECK(x->neighbors[0]->neighbors[1] == x);
        CHECK(i != 2 || x->neighbors[2] == x);
    }
    CHECK(x == b);
    CHECK(!cloneGraph(0));
    struct Node one = {7, 0, 0};
    CHECK(cloneGraph(&one)->val == 7 && cloneGraph(&one)->numNeighbors == 0);
}
