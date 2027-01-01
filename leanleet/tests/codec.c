int main(void) {
    char *s = serialize(tree(1, tree(-2, 0, 0), tree(3, tree(4, 0, 0), 0)));
    CHECK(!strcmp(s, "1 -2 . . 3 4 . . ."));
    struct TreeNode *t = deserialize(s);
    CHECK(t->val == 1 && t->left->val == -2 && !t->left->left && !t->left->right);
    CHECK(t->right->val == 3 && t->right->left->val == 4 && !t->right->right);
    CHECK(!deserialize(serialize(0)));
}
