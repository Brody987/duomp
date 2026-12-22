// Calls a function of the game by its address, and stays standing when that function fails: a fault in there
// would otherwise end in the script hook, which takes this mod's rounds away for good, or freeze the game over
// its lock for scripts. Nothing of Rust's is between the call and what catches the fault.
//
// The lock, as its own two functions (0x4B40, 0x4D9DAB0) have it: who holds it in the upper half of the first
// eight bytes, all ones for nobody, and how many times over at +10h. A thread's number is kept by the thread
// itself, at +1454h of what the game keeps for each, all ones before it was first asked for.
#include <malloc.h>
#include <stdint.h>
#include <windows.h>

typedef uint8_t byte_t;
typedef uint32_t U;
typedef uint64_t Q;
typedef struct { Q result, at; U code; } Out;
// With `...` each of the first four goes in both registers it could be looked for in, the one for whole numbers
// and the one for fractions. So one kind of call does for all of them; what isn't asked for is passed over.
typedef Q (*Any)(double, ...);

static int caught(const EXCEPTION_RECORD *r, Out *out) {
    U code = r->ExceptionCode;
    // Lesser ones are messages, for whoever listens to those.
    if (code >> 30 != 3 && code != (U)EXCEPTION_BREAKPOINT && code != (U)EXCEPTION_SINGLE_STEP) return EXCEPTION_CONTINUE_SEARCH;
    out->code = code;
    out->at = (Q)r->ExceptionAddress;
    return EXCEPTION_EXECUTE_HANDLER;
}

// The six are passed on bit by bit, whatever they are. 1 it came back, 0 it failed.
int safely_call(Any f, const double *a, Out *out) {
    __try {
        out->result = f(a[0], a[1], a[2], a[3], a[4], a[5]);
        return 1;
    } __except(caught((GetExceptionInformation())->ExceptionRecord, out)) {}
    if (out->code == (U)EXCEPTION_STACK_OVERFLOW) _resetstkoflw();
    return 0;
}

// Where in the thread's list of places the game's own is: the first, unless it was loaded as one module of several.
static U place;
void safely_place(U at) { place = at; }

// How many times over the thread that asks has the lock. `me`: where its number is, 0 for the game's own place.
int safely_depth(const byte_t *lock, const U *me) {
    __try {
        U who = me ? *me : *(const U *)(*(const byte_t *const *)(__readgsqword(0x58) + place) + 0x1454);
        return who != ~0u && *(const volatile U *)(lock + 4) == who ? *(const volatile int *)(lock + 0x10) : 0;
    } __except(EXCEPTION_EXECUTE_HANDLER) { return 0; }
}

// Gives it back until this thread has it `to` times, and never once more. How often, or -1 when that failed.
int safely_give_back(byte_t *lock, const U *me, void (*give)(byte_t *), int to) {
    __try {
        for (int n = 0; ; ++n) {
            int deep = safely_depth(lock, me);
            if (deep <= to) return n;
            if (n >= 100) return -1;
            give(lock);
            if (safely_depth(lock, me) != deep - 1) return -1;
        }
    } __except(EXCEPTION_EXECUTE_HANDLER) { return -1; }
}
