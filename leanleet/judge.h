// What LeetCode puts before a solution, and what the tests use.
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct ListNode {
    int val;
    struct ListNode *next;
};
struct TreeNode {
    int val;
    struct TreeNode *left, *right;
};

#define CHECK(x)                                              \
    do {                                                      \
        if (!(x)) {                                           \
            printf("%s:%d: not so: %s\n", __FILE__, __LINE__, #x); \
            exit(1);                                          \
        }                                                     \
    } while (0)

#define LEN(a) ((int)(sizeof(a) / sizeof((a)[0])))

static inline struct ListNode *list(int n, int const *a) {
    struct ListNode *l = 0;
    while (n-- > 0) {
        struct ListNode *c = malloc(sizeof *c);
        *c = (struct ListNode){a[n], l};
        l = c;
    }
    return l;
}
static inline struct TreeNode *tree(int val, struct TreeNode *left, struct TreeNode *right) {
    struct TreeNode *t = malloc(sizeof *t);
    *t = (struct TreeNode){val, left, right};
    return t;
}
