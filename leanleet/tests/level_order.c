int main(void) {
    int n, *m;
    int **r = levelOrder(tree(3, tree(9, 0, 0), tree(20, tree(15, 0, 0), tree(-7, 0, 0))), &n, &m);
    CHECK(n == 3 && m[0] == 1 && m[1] == 2 && m[2] == 2);
    CHECK(r[0][0] == 3 && r[1][0] == 9 && r[1][1] == 20 && r[2][0] == 15 && r[2][1] == -7);
    levelOrder(0, &n, &m);
    CHECK(n == 0);
}
