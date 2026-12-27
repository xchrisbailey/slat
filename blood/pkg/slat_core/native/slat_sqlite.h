#pragma once
#include <stddef.h>
#include <stdint.h>

// Status codes returned by slat_sqlite_* functions (matching SQLite codes).
#define SLAT_SQLITE_OK   0
#define SLAT_SQLITE_ROW  100
#define SLAT_SQLITE_DONE 101

uint64_t slat_sqlite_open(const uint8_t *path, size_t path_len, int32_t *out_rc);
int32_t slat_sqlite_close(uint64_t db_handle);
int32_t slat_sqlite_exec(uint64_t db_handle, const uint8_t *sql, size_t sql_len);
uint64_t slat_sqlite_prepare(uint64_t db_handle, const uint8_t *sql, size_t sql_len, int32_t *out_rc);
int32_t slat_sqlite_finalize(uint64_t stmt_handle);
int32_t slat_sqlite_reset(uint64_t stmt_handle);
int32_t slat_sqlite_clear_bindings(uint64_t stmt_handle);
int32_t slat_sqlite_bind_i64(uint64_t stmt_handle, int32_t index, int64_t val);
int32_t slat_sqlite_bind_f64(uint64_t stmt_handle, int32_t index, double val);
int32_t slat_sqlite_bind_text(uint64_t stmt_handle, int32_t index, const uint8_t *data, size_t len);
int32_t slat_sqlite_bind_null(uint64_t stmt_handle, int32_t index);
int32_t slat_sqlite_step(uint64_t stmt_handle);
int32_t slat_sqlite_column_is_null(uint64_t stmt_handle, int32_t col);
int64_t slat_sqlite_column_i64(uint64_t stmt_handle, int32_t col);
double slat_sqlite_column_f64(uint64_t stmt_handle, int32_t col);
uint64_t slat_sqlite_column_text_len(uint64_t stmt_handle, int32_t col);
uint64_t slat_sqlite_column_text_copy(uint64_t stmt_handle, int32_t col, uint8_t *out_buf, size_t out_cap);
int32_t slat_sqlite_changes(uint64_t db_handle);
uint64_t slat_sqlite_errmsg(uint64_t db_handle, uint8_t *out_buf, size_t out_cap);
