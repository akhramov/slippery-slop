#include <malloc.h>

static void example(void) {
    LRUCache *c = lRUCacheCreate(2);
    lRUCachePut(c, 1, 1);
    lRUCachePut(c, 2, 2);
    CHECK(lRUCacheGet(c, 1) == 1);
    lRUCachePut(c, 3, 3);
    CHECK(lRUCacheGet(c, 2) == -1);
    lRUCachePut(c, 4, 4);
    CHECK(lRUCacheGet(c, 1) == -1);
    CHECK(lRUCacheGet(c, 3) == 3);
    CHECK(lRUCacheGet(c, 4) == 4);
    lRUCacheFree(c);
}

int main(void) {
    example();
    size_t before = mallinfo2().uordblks;
    for (int i = 0; i < 100; i++) example();
    CHECK(mallinfo2().uordblks == before);

    // Too slow if the state were copied each time.
    LRUCache *c = lRUCacheCreate(3000);
    for (int i = 0; i < 200000; i++) lRUCachePut(c, i % 10000, i);
    for (int k = 0; k < 10000; k++) CHECK(lRUCacheGet(c, k) == (k < 7000 ? -1 : 190000 + k));
    lRUCacheFree(c);
}
