static int bad, calls;
bool isBadVersion(int version) {
    calls++;
    return version >= bad;
}
int main(void) {
    int n = 2147483647, bads[] = {1, 2, 1702766719, n - 1, n};
    for (int i = 0; i < LEN(bads); i++) {
        bad = bads[i], calls = 0;
        CHECK(firstBadVersion(n) == bad);
        CHECK(calls < 40);
    }
}
