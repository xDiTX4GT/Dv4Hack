from datetime import datetime, timedelta
import random

from backend.app.database import SessionLocal
from backend.app.models import SaleLog, UsageLog

db = SessionLocal()

payment_methods = [
    "DANA",
    "GoPay",
    "OVO",
    "QRIS",
]

endpoints = [
    "quizizz",
    "kahoot"
]

today = datetime.now()

# nilai awal
sales_level = random.randint(1, 4)
usage_level = random.randint(60, 150)

for i in range(90):

    current_day = today - timedelta(days=(89 - i))

    # ===============================
    # SALES
    # ===============================

    # naik/turun sedikit setiap hari
    sales_level += random.randint(-2, 2)
    sales_level = max(0, min(sales_level, 10))

    # weekend sedikit lebih ramai
    if current_day.weekday() >= 5:
        sales_count = int(sales_level * 1.3)
    else:
        sales_count = sales_level

    # kadang ada spike
    if random.random() < 0.05:
        sales_count += random.randint(5, 10)

    for _ in range(sales_count):

        sale = SaleLog(
            license_code=f"DH-{random.randint(10000,99999)}",
            owner=f"User {random.randint(1,500)}",
            amount=random.choice([
                5000,
                15000
            ]),
            phone=f"08{random.randint(1000000000,9999999999)}",
            payment_method=random.choice(payment_methods),
            created_at=current_day
        )

        db.add(sale)

    # ===============================
    # USAGE
    # ===============================

    usage_level += random.randint(-25, 25)
    usage_level = max(20, min(usage_level, 400))

    if current_day.weekday() >= 5:
        usage_count = int(usage_level * 1.2)
    else:
        usage_count = usage_level

    # spike acak
    if random.random() < 0.07:
        usage_count += random.randint(100, 250)

    for _ in range(usage_count):

        status = random.choices(
            [200, 400, 404, 500],
            weights=[95, 2, 2, 1]
        )[0]

        usage = UsageLog(
            license_code=f"DH-{random.randint(10000,99999)}",
            endpoint=random.choice(endpoints),
            pin=str(random.randint(100000, 999999)),
            status_code=status,
            created_at=current_day
        )

        db.add(usage)

db.commit()
db.close()

print("Dummy data berhasil dibuat.")