static int at;
static bool more() { return at < 3; }
static int step() { return ++at; }
int main(void) {
    struct PeekingIterator *p = Constructor(&(struct Iterator){more, step});
    CHECK(next(p) == 1);
    CHECK(peek(p) == 2);
    CHECK(next(p) == 2);
    CHECK(hasNext(p));
    CHECK(next(p) == 3);
    CHECK(!hasNext(p));
}
