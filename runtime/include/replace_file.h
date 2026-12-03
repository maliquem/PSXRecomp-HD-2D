/* replace_file.h - puts a written, closed tmp file in place of path in one
 * step, so a crash or a full disk mid-write leaves the old file whole. On
 * Windows a scanner or another program reading path holds it for a moment:
 * tried again for up to ~200 ms. 1 done, 0 not (path untouched). */
#ifndef PSX_REPLACE_FILE_H
#define PSX_REPLACE_FILE_H

#ifdef _WIN32
#include <windows.h>
#else
#include <stdio.h>
#endif

static inline int psx_replace_file(const char *tmp, const char *path) {
#ifdef _WIN32
    for (int i = 0;; i++) {
        if (MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) return 1;
        const DWORD e = GetLastError();
        if (i == 10 || (e != ERROR_ACCESS_DENIED && e != ERROR_SHARING_VIOLATION)) return 0;
        Sleep(20);
    }
#else
    return rename(tmp, path) == 0;
#endif
}

#endif
