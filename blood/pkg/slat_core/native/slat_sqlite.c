#include "slat_sqlite.h"

#include <sqlite3.h>
#include <stdlib.h>
#include <string.h>

#define SLAT_STMT_CACHE_CAP 32u
#define SLAT_TOPK_MAX       256u

typedef struct slat_cached_stmt {
    sqlite3_stmt *stmt;
    char *sql;
    size_t sql_len;
    uint64_t sql_hash;
    uint8_t in_use;
} slat_cached_stmt_t;

typedef struct slat_hist_top {
    int64_t id;
    int64_t visit_count;
    int64_t last_visit_epoch;
    double frecency;
} slat_hist_top_t;

typedef struct slat_db {
    sqlite3 *db;
    sqlite3_stmt *stmt_record_visit;
    sqlite3_stmt *stmt_search_history_fts;
    sqlite3_stmt *stmt_search_history_fts_ids;
    sqlite3_stmt *stmt_search_history_recent;
    sqlite3_stmt *stmt_history_by_id;
    slat_cached_stmt_t cache[SLAT_STMT_CACHE_CAP];
    uint32_t cache_count;
    uint32_t cache_evict_cursor;
    uint32_t top_count;
    uint32_t top_cursor;
    uint8_t by_id_active;
    slat_hist_top_t top_heap[SLAT_TOPK_MAX];
} slat_db_t;

static inline int is_topk_handle(uint64_t handle) {
    return (handle & 1ull) != 0ull;
}

static inline slat_db_t *unwrap_topk_db(uint64_t handle) {
    return (slat_db_t *)(uintptr_t)(handle & ~1ull);
}

static inline int hist_better(const slat_hist_top_t *a, const slat_hist_top_t *b) {
    if (a->frecency != b->frecency) {
        return a->frecency > b->frecency;
    }
    if (a->last_visit_epoch != b->last_visit_epoch) {
        return a->last_visit_epoch > b->last_visit_epoch;
    }
    return a->id < b->id;
}

static inline void topk_sift_down(slat_hist_top_t *heap, uint32_t len, uint32_t idx) {
    slat_hist_top_t item = heap[idx];
    for (;;) {
        uint32_t left = (idx << 1u) + 1u;
        if (left >= len) {
            break;
        }
        uint32_t worst = left;
        uint32_t right = left + 1u;
        if (right < len && hist_better(&heap[worst], &heap[right])) {
            worst = right;
        }
        // Min-heap by quality: parent should be worse than both children.
        if (!hist_better(&item, &heap[worst])) {
            break;
        }
        heap[idx] = heap[worst];
        idx = worst;
    }
    heap[idx] = item;
}

static inline void topk_sift_up(slat_hist_top_t *heap, uint32_t idx) {
    slat_hist_top_t item = heap[idx];
    while (idx > 0u) {
        uint32_t parent = (idx - 1u) >> 1u;
        if (!hist_better(&heap[parent], &item)) {
            break;
        }
        heap[idx] = heap[parent];
        idx = parent;
    }
    heap[idx] = item;
}

static uint64_t fnv1a_hash(const uint8_t *data, size_t len) {
    uint64_t h = 14695981039346656037ull;
    for (size_t i = 0u; i < len; ++i) {
        h ^= (uint64_t)data[i];
        h *= 1099511628211ull;
    }
    return h;
}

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
    char stack_path[512];
    char *heap_path = NULL;
    const char *cpath = NULL;
    if (path_len < sizeof(stack_path)) {
        if (path_len > 0u && path) {
            memcpy(stack_path, path, path_len);
        }
        stack_path[path_len] = '\0';
        cpath = stack_path;
    } else {
        heap_path = dup_cstr(path, path_len);
        if (!heap_path) {
            if (out_rc) {
                *out_rc = SQLITE_NOMEM;
            }
            return 0u;
        }
        cpath = heap_path;
    }

    slat_db_t *sdb = (slat_db_t *)calloc(1u, sizeof(slat_db_t));
    if (!sdb) {
        free(heap_path);
        if (out_rc) {
            *out_rc = SQLITE_NOMEM;
        }
        return 0u;
    }

    sqlite3 *db = NULL;
    int flags = SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_NOMUTEX;
    int rc = sqlite3_open_v2(cpath, &db, flags, NULL);
    free(heap_path);
    if (out_rc) {
        *out_rc = rc;
    }
    if (rc != SQLITE_OK) {
        if (db) {
            sqlite3_close(db);
        }
        free(sdb);
        return 0u;
    }
    sqlite3_busy_timeout(db, 5000);
    sdb->db = db;
    return (uint64_t)(uintptr_t)sdb;
}

int32_t slat_sqlite_close(uint64_t db_handle) {
    if (db_handle == 0u) {
        return SQLITE_OK;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    if (sdb->stmt_record_visit) {
        sqlite3_finalize(sdb->stmt_record_visit);
        sdb->stmt_record_visit = NULL;
    }
    if (sdb->stmt_search_history_fts) {
        sqlite3_finalize(sdb->stmt_search_history_fts);
        sdb->stmt_search_history_fts = NULL;
    }
    if (sdb->stmt_search_history_fts_ids) {
        sqlite3_finalize(sdb->stmt_search_history_fts_ids);
        sdb->stmt_search_history_fts_ids = NULL;
    }
    if (sdb->stmt_search_history_recent) {
        sqlite3_finalize(sdb->stmt_search_history_recent);
        sdb->stmt_search_history_recent = NULL;
    }
    if (sdb->stmt_history_by_id) {
        sqlite3_finalize(sdb->stmt_history_by_id);
        sdb->stmt_history_by_id = NULL;
    }
    for (uint32_t i = 0u; i < sdb->cache_count; ++i) {
        if (sdb->cache[i].stmt) {
            sqlite3_finalize(sdb->cache[i].stmt);
            sdb->cache[i].stmt = NULL;
        }
        free(sdb->cache[i].sql);
        sdb->cache[i].sql = NULL;
    }
    int rc = sqlite3_close_v2(sdb->db);
    free(sdb);
    return rc;
}

int32_t slat_sqlite_exec(uint64_t db_handle, const uint8_t *sql, size_t sql_len) {
    if (db_handle == 0u) {
        return SQLITE_MISUSE;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    char stack_sql[512];
    char *heap_sql = NULL;
    const char *csql = NULL;
    if (sql_len < sizeof(stack_sql)) {
        if (sql_len > 0u && sql) {
            memcpy(stack_sql, sql, sql_len);
        }
        stack_sql[sql_len] = '\0';
        csql = stack_sql;
    } else {
        heap_sql = dup_cstr(sql, sql_len);
        if (!heap_sql) {
            return SQLITE_NOMEM;
        }
        csql = heap_sql;
    }
    int rc = sqlite3_exec(sdb->db, csql, NULL, NULL, NULL);
    free(heap_sql);
    return rc;
}

uint64_t slat_sqlite_prepare(uint64_t db_handle, const uint8_t *sql, size_t sql_len, int32_t *out_rc) {
    if (out_rc) {
        *out_rc = SQLITE_MISUSE;
    }
    if (db_handle == 0u || (!sql && sql_len > 0u)) {
        return 0u;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    sqlite3_stmt *stmt = NULL;
    int rc = sqlite3_prepare_v2(sdb->db, (const char *)sql, (int)sql_len, &stmt, NULL);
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

uint64_t slat_sqlite_prepare_cached(uint64_t db_handle, const uint8_t *sql, size_t sql_len, int32_t *out_rc) {
    if (out_rc) {
        *out_rc = SQLITE_MISUSE;
    }
    if (db_handle == 0u || (!sql && sql_len > 0u)) {
        return 0u;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    uint64_t hash = fnv1a_hash(sql, sql_len);

    for (uint32_t i = 0u; i < sdb->cache_count; ++i) {
        slat_cached_stmt_t *entry = &sdb->cache[i];
        if (!entry->in_use && entry->sql_hash == hash && entry->sql_len == sql_len
            && (sql_len == 0u || memcmp(entry->sql, sql, sql_len) == 0)) {
            entry->in_use = 1u;
            if (out_rc) {
                *out_rc = SQLITE_OK;
            }
            return (uint64_t)(uintptr_t)entry->stmt;
        }
    }

    sqlite3_stmt *stmt = NULL;
    int rc = sqlite3_prepare_v3(
        sdb->db,
        (const char *)sql,
        (int)sql_len,
        SQLITE_PREPARE_PERSISTENT,
        &stmt,
        NULL
    );
    if (out_rc) {
        *out_rc = rc;
    }
    if (rc != SQLITE_OK) {
        if (stmt) {
            sqlite3_finalize(stmt);
        }
        return 0u;
    }

    char *sql_copy = dup_cstr(sql, sql_len);
    if (sql_copy) {
        slat_cached_stmt_t *slot = NULL;
        if (sdb->cache_count < SLAT_STMT_CACHE_CAP) {
            slot = &sdb->cache[sdb->cache_count++];
        } else {
            for (uint32_t n = 0u; n < SLAT_STMT_CACHE_CAP; ++n) {
                uint32_t idx = (sdb->cache_evict_cursor + n) % SLAT_STMT_CACHE_CAP;
                if (!sdb->cache[idx].in_use) {
                    slot = &sdb->cache[idx];
                    sdb->cache_evict_cursor = (idx + 1u) % SLAT_STMT_CACHE_CAP;
                    sqlite3_finalize(slot->stmt);
                    free(slot->sql);
                    break;
                }
            }
        }
        if (slot) {
            slot->stmt = stmt;
            slot->sql = sql_copy;
            slot->sql_len = sql_len;
            slot->sql_hash = hash;
            slot->in_use = 1u;
        } else {
            free(sql_copy);
        }
    }

    return (uint64_t)(uintptr_t)stmt;
}

int32_t slat_sqlite_release_cached(uint64_t db_handle, uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_OK;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    if (db_handle == 0u) {
        return sqlite3_finalize(stmt);
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    for (uint32_t i = 0u; i < sdb->cache_count; ++i) {
        if (sdb->cache[i].stmt == stmt) {
            int rc = sqlite3_reset(stmt);
            sqlite3_clear_bindings(stmt);
            sdb->cache[i].in_use = 0u;
            return rc;
        }
    }
    return sqlite3_finalize(stmt);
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

static inline sqlite3_stmt *resolve_read_stmt(uint64_t stmt_handle) {
    if (is_topk_handle(stmt_handle)) {
        return unwrap_topk_db(stmt_handle)->stmt_history_by_id;
    }
    return (sqlite3_stmt *)(uintptr_t)stmt_handle;
}

int32_t slat_sqlite_column_is_null(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 1;
    }
    sqlite3_stmt *stmt = resolve_read_stmt(stmt_handle);
    if (!stmt) {
        return 1;
    }
    return sqlite3_column_type(stmt, col) == SQLITE_NULL ? 1 : 0;
}

int64_t slat_sqlite_column_i64(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0;
    }
    sqlite3_stmt *stmt = resolve_read_stmt(stmt_handle);
    if (!stmt) {
        return 0;
    }
    return (int64_t)sqlite3_column_int64(stmt, col);
}

double slat_sqlite_column_f64(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0.0;
    }
    sqlite3_stmt *stmt = resolve_read_stmt(stmt_handle);
    if (!stmt) {
        return 0.0;
    }
    return sqlite3_column_double(stmt, col);
}

uint64_t slat_sqlite_column_text_len(uint64_t stmt_handle, int32_t col) {
    if (stmt_handle == 0u) {
        return 0u;
    }
    sqlite3_stmt *stmt = resolve_read_stmt(stmt_handle);
    if (!stmt || sqlite3_column_type(stmt, col) == SQLITE_NULL) {
        return 0u;
    }
    int n = sqlite3_column_bytes(stmt, col);
    return n > 0 ? (uint64_t)n : 0u;
}

uint64_t slat_sqlite_column_text_copy(uint64_t stmt_handle, int32_t col, uint8_t *out_buf, size_t out_cap) {
    if (stmt_handle == 0u || !out_buf || out_cap == 0u) {
        return 0u;
    }
    sqlite3_stmt *stmt = resolve_read_stmt(stmt_handle);
    if (!stmt || sqlite3_column_type(stmt, col) == SQLITE_NULL) {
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
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    return sqlite3_changes(sdb->db);
}

uint64_t slat_sqlite_errmsg(uint64_t db_handle, uint8_t *out_buf, size_t out_cap) {
    if (db_handle == 0u || !out_buf || out_cap == 0u) {
        return 0u;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    const char *msg = sqlite3_errmsg(sdb->db);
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

int32_t slat_sqlite_record_visit(
    uint64_t db_handle,
    const uint8_t *url,
    size_t url_len,
    const uint8_t *title,
    size_t title_len,
    int64_t now_epoch
) {
    if (db_handle == 0u) {
        return SQLITE_MISUSE;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    if (!sdb->stmt_record_visit) {
        static const char kSql[] =
            "INSERT INTO history (url, title, visit_count, last_visit_epoch) "
            "VALUES (?1, ?2, 1, ?3) "
            "ON CONFLICT(url) DO UPDATE SET "
            "title = excluded.title, "
            "visit_count = history.visit_count + 1, "
            "last_visit_epoch = MAX(history.last_visit_epoch, excluded.last_visit_epoch)";
        int rc = sqlite3_prepare_v3(
            sdb->db,
            kSql,
            (int)(sizeof(kSql) - 1u),
            SQLITE_PREPARE_PERSISTENT,
            &sdb->stmt_record_visit,
            NULL
        );
        if (rc != SQLITE_OK) {
            if (sdb->stmt_record_visit) {
                sqlite3_finalize(sdb->stmt_record_visit);
                sdb->stmt_record_visit = NULL;
            }
            return rc;
        }
    }
    sqlite3_stmt *stmt = sdb->stmt_record_visit;
    const char *url_ptr = (url_len == 0u || !url) ? "" : (const char *)url;
    const char *title_ptr = (title_len == 0u || !title) ? "" : (const char *)title;
    int rc = sqlite3_bind_text(stmt, 1, url_ptr, (int)url_len, SQLITE_STATIC);
    if (rc == SQLITE_OK) {
        rc = sqlite3_bind_text(stmt, 2, title_ptr, (int)title_len, SQLITE_STATIC);
    }
    if (rc == SQLITE_OK) {
        rc = sqlite3_bind_int64(stmt, 3, (sqlite3_int64)now_epoch);
    }
    if (rc == SQLITE_OK) {
        rc = sqlite3_step(stmt);
    }
    (void)sqlite3_reset(stmt);
    return rc;
}

uint64_t slat_sqlite_begin_history_search(
    uint64_t db_handle,
    int64_t now_epoch,
    const uint8_t *fts_query,
    size_t fts_len,
    int64_t limit,
    int32_t *out_rc
) {
    if (out_rc) {
        *out_rc = SQLITE_MISUSE;
    }
    if (db_handle == 0u) {
        return 0u;
    }
    slat_db_t *sdb = (slat_db_t *)(uintptr_t)db_handle;
    sqlite3_stmt *stmt = NULL;
    int rc = SQLITE_OK;

    if (fts_len > 0u && limit >= 1 && (uint64_t)limit <= SLAT_TOPK_MAX) {
        if (!sdb->stmt_search_history_fts_ids) {
            static const char kSqlFtsIds[] =
                "SELECT h.id, h.visit_count, h.last_visit_epoch "
                "FROM history_fts "
                "JOIN history h ON h.id = history_fts.rowid "
                "WHERE history_fts MATCH ?1";
            rc = sqlite3_prepare_v3(
                sdb->db,
                kSqlFtsIds,
                (int)(sizeof(kSqlFtsIds) - 1u),
                SQLITE_PREPARE_PERSISTENT,
                &sdb->stmt_search_history_fts_ids,
                NULL
            );
            if (rc != SQLITE_OK) {
                if (sdb->stmt_search_history_fts_ids) {
                    sqlite3_finalize(sdb->stmt_search_history_fts_ids);
                    sdb->stmt_search_history_fts_ids = NULL;
                }
                if (out_rc) {
                    *out_rc = rc;
                }
                return 0u;
            }
        }
        if (!sdb->stmt_history_by_id) {
            static const char kSqlById[] =
                "SELECT url, title FROM history WHERE id = ?1";
            rc = sqlite3_prepare_v3(
                sdb->db,
                kSqlById,
                (int)(sizeof(kSqlById) - 1u),
                SQLITE_PREPARE_PERSISTENT,
                &sdb->stmt_history_by_id,
                NULL
            );
            if (rc != SQLITE_OK) {
                if (sdb->stmt_history_by_id) {
                    sqlite3_finalize(sdb->stmt_history_by_id);
                    sdb->stmt_history_by_id = NULL;
                }
                if (out_rc) {
                    *out_rc = rc;
                }
                return 0u;
            }
        }

        stmt = sdb->stmt_search_history_fts_ids;
        const char *qptr = fts_query ? (const char *)fts_query : "";
        rc = sqlite3_bind_text(stmt, 1, qptr, (int)fts_len, SQLITE_STATIC);
        if (rc != SQLITE_OK) {
            (void)sqlite3_reset(stmt);
            if (out_rc) {
                *out_rc = rc;
            }
            return 0u;
        }

        uint32_t k = (uint32_t)limit;
        uint32_t heap_len = 0u;
        slat_hist_top_t *heap = sdb->top_heap;

        for (;;) {
            rc = sqlite3_step(stmt);
            if (rc == SQLITE_DONE) {
                break;
            }
            if (rc != SQLITE_ROW) {
                (void)sqlite3_reset(stmt);
                if (out_rc) {
                    *out_rc = rc;
                }
                return 0u;
            }
            int64_t vc = (int64_t)sqlite3_column_int64(stmt, 1);
            int64_t last_visit = (int64_t)sqlite3_column_int64(stmt, 2);
            int64_t age = now_epoch - last_visit;
            double age_days = (age > 0) ? ((double)age / 86400.0) : 0.0;
            double frecency = (double)vc / (1.0 + age_days);

            if (heap_len < k) {
                heap[heap_len].id = (int64_t)sqlite3_column_int64(stmt, 0);
                heap[heap_len].visit_count = vc;
                heap[heap_len].last_visit_epoch = last_visit;
                heap[heap_len].frecency = frecency;
                topk_sift_up(heap, heap_len);
                heap_len++;
            } else {
                // Fast reject against root (worst of top-K).
                if (frecency > heap[0].frecency) {
                    heap[0].id = (int64_t)sqlite3_column_int64(stmt, 0);
                    heap[0].visit_count = vc;
                    heap[0].last_visit_epoch = last_visit;
                    heap[0].frecency = frecency;
                    topk_sift_down(heap, heap_len, 0u);
                } else if (frecency == heap[0].frecency) {
                    int64_t row_id = (int64_t)sqlite3_column_int64(stmt, 0);
                    if (last_visit > heap[0].last_visit_epoch
                        || (last_visit == heap[0].last_visit_epoch && row_id < heap[0].id)) {
                        heap[0].id = row_id;
                        heap[0].visit_count = vc;
                        heap[0].last_visit_epoch = last_visit;
                        heap[0].frecency = frecency;
                        topk_sift_down(heap, heap_len, 0u);
                    }
                }
            }
        }
        (void)sqlite3_reset(stmt);

        // Sort top-K winners descending by (frecency DESC, last_visit_epoch DESC) via in-place heapsort.
        for (uint32_t end = heap_len; end > 1u; --end) {
            slat_hist_top_t worst = heap[0];
            heap[0] = heap[end - 1u];
            heap[end - 1u] = worst;
            topk_sift_down(heap, end - 1u, 0u);
        }

        sdb->top_count = heap_len;
        sdb->top_cursor = 0u;
        sdb->by_id_active = 0u;
        if (out_rc) {
            *out_rc = SQLITE_OK;
        }
        return ((uint64_t)(uintptr_t)sdb) | 1ull;
    }

    if (fts_len == 0u) {
        if (!sdb->stmt_search_history_recent) {
            static const char kSqlRecent[] =
                "SELECT url, title, visit_count, last_visit_epoch, "
                "(CAST(visit_count AS REAL) / (1.0 + MAX(0.0, CAST((?1 - last_visit_epoch) AS REAL)) / 86400.0)) AS frecency "
                "FROM history "
                "ORDER BY frecency DESC, last_visit_epoch DESC "
                "LIMIT ?2";
            rc = sqlite3_prepare_v3(
                sdb->db,
                kSqlRecent,
                (int)(sizeof(kSqlRecent) - 1u),
                SQLITE_PREPARE_PERSISTENT,
                &sdb->stmt_search_history_recent,
                NULL
            );
            if (rc != SQLITE_OK) {
                if (sdb->stmt_search_history_recent) {
                    sqlite3_finalize(sdb->stmt_search_history_recent);
                    sdb->stmt_search_history_recent = NULL;
                }
                if (out_rc) {
                    *out_rc = rc;
                }
                return 0u;
            }
        }
        stmt = sdb->stmt_search_history_recent;
        rc = sqlite3_bind_int64(stmt, 1, (sqlite3_int64)now_epoch);
        if (rc == SQLITE_OK) {
            rc = sqlite3_bind_int64(stmt, 2, (sqlite3_int64)limit);
        }
    } else {
        if (!sdb->stmt_search_history_fts) {
            static const char kSqlFts[] =
                "SELECT h.url, h.title, h.visit_count, h.last_visit_epoch, "
                "(CAST(h.visit_count AS REAL) / (1.0 + MAX(0.0, CAST((?1 - h.last_visit_epoch) AS REAL)) / 86400.0)) AS frecency "
                "FROM history_fts "
                "JOIN history h ON h.id = history_fts.rowid "
                "WHERE history_fts MATCH ?2 "
                "ORDER BY frecency DESC, h.last_visit_epoch DESC "
                "LIMIT ?3";
            rc = sqlite3_prepare_v3(
                sdb->db,
                kSqlFts,
                (int)(sizeof(kSqlFts) - 1u),
                SQLITE_PREPARE_PERSISTENT,
                &sdb->stmt_search_history_fts,
                NULL
            );
            if (rc != SQLITE_OK) {
                if (sdb->stmt_search_history_fts) {
                    sqlite3_finalize(sdb->stmt_search_history_fts);
                    sdb->stmt_search_history_fts = NULL;
                }
                if (out_rc) {
                    *out_rc = rc;
                }
                return 0u;
            }
        }
        stmt = sdb->stmt_search_history_fts;
        rc = sqlite3_bind_int64(stmt, 1, (sqlite3_int64)now_epoch);
        if (rc == SQLITE_OK) {
            const char *qptr = fts_query ? (const char *)fts_query : "";
            rc = sqlite3_bind_text(stmt, 2, qptr, (int)fts_len, SQLITE_STATIC);
        }
        if (rc == SQLITE_OK) {
            rc = sqlite3_bind_int64(stmt, 3, (sqlite3_int64)limit);
        }
    }

    if (out_rc) {
        *out_rc = rc;
    }
    if (rc != SQLITE_OK) {
        (void)sqlite3_reset(stmt);
        return 0u;
    }
    return (uint64_t)(uintptr_t)stmt;
}

int32_t slat_sqlite_step_history_row(
    uint64_t stmt_handle,
    uint8_t *out_buf,
    size_t out_cap,
    int64_t *out_meta,
    double *out_frecency
) {
    if (stmt_handle == 0u || !out_meta || !out_frecency) {
        return SQLITE_MISUSE;
    }

    if (is_topk_handle(stmt_handle)) {
        slat_db_t *sdb = unwrap_topk_db(stmt_handle);
        sqlite3_stmt *by_id = sdb->stmt_history_by_id;
        if (sdb->by_id_active && by_id) {
            (void)sqlite3_reset(by_id);
            sdb->by_id_active = 0u;
        }
        if (sdb->top_cursor >= sdb->top_count) {
            return SQLITE_DONE;
        }
        const slat_hist_top_t *item = &sdb->top_heap[sdb->top_cursor++];
        int rc = sqlite3_bind_int64(by_id, 1, (sqlite3_int64)item->id);
        if (rc != SQLITE_OK) {
            return rc;
        }
        rc = sqlite3_step(by_id);
        if (rc != SQLITE_ROW) {
            (void)sqlite3_reset(by_id);
            return rc == SQLITE_DONE ? SQLITE_ERROR : rc;
        }

        const unsigned char *url_text = sqlite3_column_text(by_id, 0);
        int url_n = sqlite3_column_bytes(by_id, 0);
        const unsigned char *title_text = sqlite3_column_text(by_id, 1);
        int title_n = sqlite3_column_bytes(by_id, 1);

        size_t ulen = (url_text && url_n > 0) ? (size_t)url_n : 0u;
        size_t tlen = (title_text && title_n > 0) ? (size_t)title_n : 0u;

        out_meta[0] = (int64_t)ulen;
        out_meta[1] = (int64_t)tlen;
        out_meta[2] = item->visit_count;
        out_meta[3] = item->last_visit_epoch;
        *out_frecency = item->frecency;

        if (ulen + tlen > out_cap || (!out_buf && (ulen + tlen) > 0u)) {
            sdb->by_id_active = 1u;
            return SLAT_SQLITE_ROW_OVERFLOW;
        }
        if (ulen > 0u) {
            memcpy(out_buf, url_text, ulen);
        }
        if (tlen > 0u) {
            memcpy(out_buf + ulen, title_text, tlen);
        }
        (void)sqlite3_reset(by_id);
        return SQLITE_ROW;
    }

    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    int rc = sqlite3_step(stmt);
    if (rc != SQLITE_ROW) {
        return rc;
    }

    const unsigned char *url_text = sqlite3_column_text(stmt, 0);
    int url_n = sqlite3_column_bytes(stmt, 0);
    const unsigned char *title_text = sqlite3_column_text(stmt, 1);
    int title_n = sqlite3_column_bytes(stmt, 1);

    size_t ulen = (url_text && url_n > 0) ? (size_t)url_n : 0u;
    size_t tlen = (title_text && title_n > 0) ? (size_t)title_n : 0u;

    out_meta[0] = (int64_t)ulen;
    out_meta[1] = (int64_t)tlen;
    out_meta[2] = (int64_t)sqlite3_column_int64(stmt, 2);
    out_meta[3] = (int64_t)sqlite3_column_int64(stmt, 3);
    *out_frecency = sqlite3_column_double(stmt, 4);

    if (ulen + tlen > out_cap || (!out_buf && (ulen + tlen) > 0u)) {
        return SLAT_SQLITE_ROW_OVERFLOW;
    }
    if (ulen > 0u) {
        memcpy(out_buf, url_text, ulen);
    }
    if (tlen > 0u) {
        memcpy(out_buf + ulen, title_text, tlen);
    }
    return SQLITE_ROW;
}

int32_t slat_sqlite_end_history_search(uint64_t stmt_handle) {
    if (stmt_handle == 0u) {
        return SQLITE_OK;
    }
    if (is_topk_handle(stmt_handle)) {
        slat_db_t *sdb = unwrap_topk_db(stmt_handle);
        int rc = SQLITE_OK;
        if (sdb->by_id_active && sdb->stmt_history_by_id) {
            rc = sqlite3_reset(sdb->stmt_history_by_id);
            sdb->by_id_active = 0u;
        }
        sdb->top_count = 0u;
        sdb->top_cursor = 0u;
        return rc;
    }
    sqlite3_stmt *stmt = (sqlite3_stmt *)(uintptr_t)stmt_handle;
    return sqlite3_reset(stmt);
}
