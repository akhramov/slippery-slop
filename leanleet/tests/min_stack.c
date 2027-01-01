int main(void) {
    MinStack *a = minStackCreate(), *b = minStackCreate();
    minStackPush(a, -2);
    minStackPush(a, 0);
    minStackPush(b, 7);
    minStackPush(a, -2147483647 - 1);
    CHECK(minStackGetMin(a) == -2147483647 - 1);
    minStackPop(a);
    CHECK(minStackTop(a) == 0);
    CHECK(minStackGetMin(a) == -2);
    CHECK(minStackGetMin(b) == 7);
    minStackFree(a);
    CHECK(minStackTop(b) == 7);
    minStackFree(b);
}
