struct NestedInteger {
    bool isInteger;
    int value, size;
    struct NestedInteger **items;
};
bool NestedIntegerIsInteger(struct NestedInteger *x) { return x->isInteger; }
int NestedIntegerGetInteger(struct NestedInteger *x) { return x->value; }
struct NestedInteger **NestedIntegerGetList(struct NestedInteger *x) { return x->items; }
int NestedIntegerGetListSize(struct NestedInteger *x) { return x->size; }

int main(void) {
    // [[1, [-2]], [], 3]
    struct NestedInteger one = {true, 1}, two = {true, -2}, three = {true, 3}, none = {false};
    struct NestedInteger in = {false, 0, 1, (struct NestedInteger *[]){&two}};
    struct NestedInteger first = {false, 0, 2, (struct NestedInteger *[]){&one, &in}};
    struct NestedIterator *i = nestedIterCreate((struct NestedInteger *[]){&first, &none, &three}, 3);
    int want[] = {1, -2, 3};
    for (int k = 0; k < 3; k++) {
        CHECK(nestedIterHasNext(i));
        CHECK(nestedIterNext(i) == want[k]);
    }
    CHECK(!nestedIterHasNext(i));
    nestedIterFree(i);
}
