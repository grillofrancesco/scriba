// The few SQLite calls the store needs. The app uses expo-sqlite
// (db.expo.ts); the tests use Node's built-in node:sqlite.

export type SqlValue = string | number | null;

export interface SqlDb {
  exec(sql: string): void;
  run(sql: string, params?: SqlValue[]): void;
  all<T>(sql: string, params?: SqlValue[]): T[];
  first<T>(sql: string, params?: SqlValue[]): T | null;
  transaction(task: () => void): void;
}
