int main(void) {
    char *s[] = {"eat", "tea", "tan", "ate", "nat", "bat"};
    int n, *m, seen = 0;
    char ***r = groupAnagrams(s, 6, &n, &m);
    CHECK(n == 3);
    for (int i = 0; i < n; i++) {
        if (m[i] == 3) CHECK(!strcmp(r[i][0], "eat") && !strcmp(r[i][1], "tea") && !strcmp(r[i][2], "ate"));
        if (m[i] == 2) CHECK(!strcmp(r[i][0], "tan") && !strcmp(r[i][1], "nat"));
        if (m[i] == 1) CHECK(!strcmp(r[i][0], "bat"));
        seen += m[i];
    }
    CHECK(seen == 6);
}
