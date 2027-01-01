int rand7() { return rand() % 7 + 1; }
int main(void) {
    int counts[11] = {0};
    for (int i = 0; i < 100000; i++) {
        int x = rand10();
        CHECK(x >= 1 && x <= 10);
        counts[x]++;
    }
    for (int i = 1; i <= 10; i++) CHECK(counts[i] > 9500 && counts[i] < 10500);
}
