int main(void) {
    struct TreeNode *p = tree(5, tree(6, 0, 0), tree(2, tree(7, 0, 0), tree(4, 0, 0))), *q = tree(1, tree(0, 0, 0), tree(8, 0, 0));
    struct TreeNode *root = tree(3, p, q);
    CHECK(lowestCommonAncestor(root, p, q) == root);
    CHECK(lowestCommonAncestor(root, p, p->right->right) == p);
    CHECK(lowestCommonAncestor(root, p->left, p->right->left) == p);
}
