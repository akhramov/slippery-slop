int main(void) {
    CHECK(lengthOfLongestSubstring("abcabcbb") == 3);
    CHECK(lengthOfLongestSubstring("bbbbb") == 1);
    CHECK(lengthOfLongestSubstring("pwwkew") == 3);
    CHECK(lengthOfLongestSubstring("") == 0);
    CHECK(lengthOfLongestSubstring("abba") == 2);
    char s[50001];
    for (int i = 0; i < 50000; i++) s[i] = ' ' + i % 95;
    s[50000] = 0;
    CHECK(lengthOfLongestSubstring(s) == 95);
}
