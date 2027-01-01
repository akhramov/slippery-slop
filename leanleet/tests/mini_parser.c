struct NestedInteger {
    bool isInteger;
    int value, size;
    struct NestedInteger *items[8];
};
struct NestedInteger *NestedIntegerInit() { return calloc(1, sizeof(struct NestedInteger)); }
void NestedIntegerSetInteger(struct NestedInteger *ni, int value) { ni->isInteger = true, ni->value = value; }
void NestedIntegerAdd(struct NestedInteger *ni, struct NestedInteger *elem) { ni->items[ni->size++] = elem; }

static char out[100];
static void show(struct NestedInteger *x) {
    if (x->isInteger) {
        sprintf(out + strlen(out), "%d", x->value);
        return;
    }
    strcat(out, "[");
    for (int i = 0; i < x->size; i++) {
        if (i) strcat(out, ",");
        show(x->items[i]);
    }
    strcat(out, "]");
}
int main(void) {
    char *in[] = {"324", "-7", "[]", "[123,[456,[-789]]]", "[[],1,[[2,0]],-3]"};
    for (int i = 0; i < LEN(in); i++) {
        out[0] = 0;
        show(deserialize(in[i]));
        CHECK(!strcmp(in[i], out));
    }
}
