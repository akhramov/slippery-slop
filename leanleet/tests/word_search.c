int main(void) {
    // Without an end, as LeetCode's are not strings.
    char a[] = {'A', 'B', 'C', 'E'}, b[] = {'S', 'F', 'C', 'S'}, c[] = {'A', 'D', 'E', 'E'};
    char *board[] = {a, b, c};
    int cols[] = {4, 4, 4};
    CHECK(exist(board, 3, cols, "ABCCED"));
    CHECK(exist(board, 3, cols, "SEE"));
    CHECK(!exist(board, 3, cols, "ABCB"));
}
