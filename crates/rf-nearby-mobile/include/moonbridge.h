/* Ay Köprüsü's core for iOS (and any C caller): the same Ferry as MoonFiles behind JSON strings.
 * Build: cargo build --release -p rf-nearby-mobile --target aarch64-apple-ios  (a static library: add "staticlib" to crate-type)
 * Every string returned is the caller's: give it back with moonbridge_free. */
#ifndef MOONBRIDGE_H
#define MOONBRIDGE_H
#include <stdint.h>

/* "" when it runs, else why not. os: "ios". */
char *moonbridge_start(const char *state_dir, const char *name, const char *inbox, const char *os);
/* One request ({"do":"pair","peer":"…"}); the answer ({"ok":true,…}). */
char *moonbridge_call(const char *json);
/* The next event ({"ev":"code",…}), or NULL when none came within timeout_ms. */
char *moonbridge_next(uint32_t timeout_ms);
void moonbridge_stop(void);
void moonbridge_free(char *s);

#endif
