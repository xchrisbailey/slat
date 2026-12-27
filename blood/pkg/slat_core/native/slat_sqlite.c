#include "slat_sqlite.h"

#include <sqlite3.h>
#include <stdlib.h>
#include <string.h>

static char *dup_cstr(const uint8_t *data, size_t len) {
    char *buf = (char *)malloc(len + 1u);
    if (!buf) {
        return NULL;
    }
    if (len > 0u && data) {
        memcpy(buf, data, len);
    }
    buf[len] = '\0';
    return buf;
}

uint64_t slat_sqlite_open(const uint8_t *path, size_t path_len, int32_t *out_rc) {
    if (out_rc) {
        *out_rc = SQLITE_ERROR;
    }
    char *cpath = dup_cstr(path, path_len);
    if (!cpath) {
        if (out_rc) {
            *out_rc = SQLITE_NOMEM;
        }
        return 0u;
    }
    sqlite3 *db = NULL;
    int flags = SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX;
    int rc = sqlite3_open_v2(cpath, &db, flags, NULL);
    free(cpath);
    if (out_rc) {
        *out_rc = rc;
    }
    if (rc != SQLITE_OK) {
        if (db) {
            sqlite3_close(db);
        }
        return 0u;
    }
    sqlite3_busy_timeout(db, 5000);
    return (uint64_t)(uintptr_t)db;
}

int32_t slat_sqlite_close(uint64_t db_handle) {
    if (db_handle == 0u) {
        return SQLITE_OK;
    }
    sqlite3 *db = (sqlite3 *)(uintptr_t)db_handle;
    return sqlite3_close_v2(db);
}

int32_t slat_sqlite_exec(uint64_t db_handle, const uint8_t *sql, size_t sql_len) {
    if (db_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3 *db = (sqlite3 *)(uintptr_t)db_handle;
    char *csql = dup_cstr(sql, sql_len);
    if (!csql) {
        return SQLITE_NOMEM;
    }
    int rc = sqlite3_exec(db, csql, NULL, NULL, NULL);
    free(csql);
    return rc;
}

uint64_t slat_sqlite_prepare(uint64_t db_handle, const uint8_t *sql, size_t sql_len, int32_t *out_rc) {
    if (out_rc) {
        *out_rc = SQLITE_MISUSE;
    }
    if (db_handle == 0u || (!sql && sql_len > 0u)) {
        return 0u;
    }
    sqlite3 *db = (sqlite3 *)(uintptr_t)db_handle;
    sqlite3_stmt *stmt = NULL;
    int rc = sqlite3_prepare_v2(db, (const char *)sql, (int)sql_len, &stmt, NULL);
    if (out_rc) {
        *out_rc = rc;
    }
    if (rc != SQLITE_OK) {
        if (stmt) {
            sqlite3_finalize(stmt);
        }
        return 0u;
    }
    return (uint64_t)(uintptr_t)stmt;
}

int32_t slat_sqlite_finalize(uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_OK;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_finalize(stmt);
}

int32_t slat_sqlite_reset(uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_reset(stmt);
}

int32_t slat_sqlite_clear_bindings(uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_clear_bindings(stmt);
}

int32_t slat_sqlite_bind_i64(uint64_t stmt_handle, int32_t index, int64_t val) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_bind_int64(stmt, index, (sqlite3_int64)val);
}

int32_t slat_sqlite_bind_f64(uint64_t stmt_handle, int32_t index, double val) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_bind_double(stmt, index, val);
}

int32_t slat_sqlite_bind_text(uint64_t stmt_handle, int32_t index, const uint8_t *data, size_t len) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    const char *ptr = (len == 0u || !data) ? "" : (const char *)data;
    return sqlite3_bind_text(stmt, index, ptr, (int)len, SQLITE_TRANSIENT);
}

int32_t slat_sqlite_bind_null(uint64_t stmt_handle, int32_t index) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_bind_null(stmt, index);
}

int32_t slat_sqlite_step(uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_MISUSE;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_step(stmt);
}

int32_t slat_sqlite_column_is_null(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 1;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_column_type(stmt, col) == SQLITE_NULL ? 1 : 0;
}

int64_t slat_sqlite_column_i64(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return (int64_t)sqlite3_column_int64(stmt, col);
}

double slat_sqlite_column_f64(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0.0;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_column_double(stmt, col);
}

uint64_t slat_sqlite_column_text_len(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0u;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    if (sqlite3_column_type(stmt, col) == SQLITE_NULL) {
        return 0u;
    }
    int n = sqlite3_column_bytes(stmt, col);
    return n > 0 ? (uint64_t)n : 0u;
}

uint64_t slat_sqlite_column_text_copy(uint64_t stmt_handle, int32_t col, uint8_t *out_buf, size_t out_cap) {
    if (stmt_handle == 0u || !out_buf || out_cap == 0u) {
        return 0u;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    if (sqlite3_column_type(stmt, col) == SQLITE_NULL) {
        return 0u;
    }
    const unsigned char *text = sqlite3_column_text(stmt, col);
    int n = sqlite3_column_bytes(stmt, col);
    if (!text || n <= 0) {
        return 0u;
    }
    size_t copy_len = (size_t)n;
    if (copy_len > out_cap) {
        copy_len = out_cap;
    }
    memcpy(out_buf, text, copy_len);
    return (uint64_t)copy_len;
}

int32_t slat_sqlite_changes(uint64_t db_handle) {
    if (db_handle == 0u) {
        return 0;
    }
    sqlite3 *db = (sqlite3 *)(uintptr_t)db_handle;
    return sqlite3_changes(db);
}

uint64_t slat_sqlite_errmsg(uint64_t db_handle, uint8_t *out_buf, size_t out_cap) {
    if (db_handle == 0u || !out_buf || out_cap == 0u) {
        return 0u;
    }
    sqlite3 *db = (sqlite3 *)(uintptr_t)db_handle;
    const char *msg = sqlite3_errmsg(db);
    if (!msg) {
        return 0u;
    }
    size_t len = strlen(msg);
    if (len > out_cap) {
        len = out_cap;
    }
    memcpy(out_buf, msg, len);
    return (uint64_t)len;
}
