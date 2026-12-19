from datetime import date, datetime, timedelta
import random
import string

from backend.app.database import SessionLocal
from backend.app.models import License

db = SessionLocal()

names = [
    "Rajesh", "Ngurah", "Deva", "Riyu", "Stanley",
    "Wildan", "Farhan", "Euriken", "Naren", "Dika",
    "Socha", "Yanto", "Kepin", "Kailas", "Alex"
]

devices = [
    "Chrome Windows 11",
    "Chrome Android",
    "Edge Windows 10",
    "Firefox Linux",
    "Brave Android",
    "Safari iPhone",
    "Chrome macOS",
    "Kiwi Browser Android"
]


def generate_code():
    chars = string.ascii_uppercase + string.digits
    return "DH-" + "".join(random.choices(chars, k=12))


def generate_device_id():
    chars = string.ascii_lowercase + string.digits
    return "".join(random.choices(chars, k=32))


today = date.today()
now = datetime.now()

for _ in range(112):

    # ===== status license =====
    if random.random() < 0.8:
        expired_date = today + timedelta(days=random.randint(1, 365))
        active = True
    else:
        expired_date = today - timedelta(days=random.randint(1, 90))
        active = False

    # ===== device binding =====
    already_used = random.random() < 0.85

    if already_used:
        bound_days_ago = random.randint(1, 120)

        bound_at = now - timedelta(days=bound_days_ago)

        # last seen lebih baru dari bound_at
        last_seen = bound_at + timedelta(
            days=random.randint(0, bound_days_ago)
        )

        device_id = generate_device_id()
        device_name = random.choice(devices)

    else:
        bound_at = None
        last_seen = None
        device_id = None
        device_name = None

    # ===== CheatNetwork account =====
    rand = random.random()

    if rand < 0.60:
        cheatnetwork_account_id = 1
    elif rand < 0.95:
        cheatnetwork_account_id = 2
    else:
        cheatnetwork_account_id = None

    lic = License(
        code=generate_code(),
        owner=random.choice(names),
        expired=expired_date,
        active=active,
        device_id=device_id,
        device_name=device_name,
        bound_at=bound_at,
        last_seen=last_seen,
        cheatnetwork_account_id=cheatnetwork_account_id
    )

    db.add(lic)

db.commit()
db.close()

print("100 dummy license berhasil dibuat.")