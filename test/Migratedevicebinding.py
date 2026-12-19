"""
Migration: Tambah kolom device binding ke tabel licenses

Jalankan sekali saja:
    python migrate_device_binding.py

Script ini aman dijalankan berkali-kali (idempotent via IF NOT EXISTS / EXCEPTION handling).
"""

import os
from dotenv import load_dotenv
from sqlalchemy import create_engine, text

load_dotenv()

DATABASE_URL = os.getenv("DATABASE_URL")
if DATABASE_URL and DATABASE_URL.startswith("postgres://"):
    DATABASE_URL = DATABASE_URL.replace("postgres://", "postgresql://")

if not DATABASE_URL:
    raise ValueError("DATABASE_URL tidak ditemukan di environment")

engine = create_engine(DATABASE_URL)

COLUMNS = [
    ("device_id",   "VARCHAR(200)"),
    ("device_name", "VARCHAR(200)"),
    ("bound_at",    "TIMESTAMP"),
    ("last_seen",   "TIMESTAMP"),
]

def run_migration():
    with engine.connect() as conn:
        for col_name, col_type in COLUMNS:
            try:
                conn.execute(text(
                    f"ALTER TABLE licenses ADD COLUMN IF NOT EXISTS {col_name} {col_type}"
                ))
                conn.commit()
                print(f"[OK] Kolom '{col_name}' berhasil ditambahkan.")
            except Exception as e:
                conn.rollback()
                # Mungkin sudah ada (DB yang tidak support IF NOT EXISTS)
                print(f"[SKIP] Kolom '{col_name}': {e}")

    print("\nMigrasi selesai.")

if __name__ == "__main__":
    run_migration()