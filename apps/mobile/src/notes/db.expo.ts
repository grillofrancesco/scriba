import * as SQLite from "expo-sqlite";
import type { SqlDb, SqlValue } from "./db";

/** Opens (or creates) the app's notes database in the app's private storage. */
export function openExpoDb(name = "notes.db"): SqlDb {
  const db = SQLite.openDatabaseSync(name);
  return {
    exec: (sql) => db.execSync(sql),
    run: (sql, params: SqlValue[] = []) => {
      db.runSync(sql, params);
    },
    all: <T,>(sql: string, params: SqlValue[] = []) => db.getAllSync<T>(sql, params),
    first: <T,>(sql: string, params: SqlValue[] = []) => db.getFirstSync<T>(sql, params),
    transaction: (task) => db.withTransactionSync(task),
  };
}
