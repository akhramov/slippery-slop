int main(void) {
    int w[] = {1, 3, 6}, counts[3] = {0};
    Solution *s = solutionCreate(w, LEN(w));
    for (int i = 0; i < 100000; i++) {
        int x = solutionPickIndex(s);
        CHECK(x >= 0 && x < 3);
        counts[x]++;
    }
    for (int i = 0; i < 3; i++) CHECK(abs(counts[i] - w[i] * 10000) < 700);
    solutionFree(s);
}
