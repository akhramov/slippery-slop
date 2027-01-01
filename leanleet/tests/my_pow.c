int main(void) {
    CHECK(myPow(2, 10) == 1024);
    CHECK(fabs(myPow(2.1, 3) - 9.261) < 1e-9);
    CHECK(myPow(2, -2) == 0.25);
    CHECK(myPow(1, -2147483647 - 1) == 1);
}
