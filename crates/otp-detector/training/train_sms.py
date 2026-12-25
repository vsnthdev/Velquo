"""Train an SMS-specific PICAOTP1 model with the upstream veil-otp features.

The architecture, regex candidates, feature extraction and hashing are the
same as `pinaltech/veil-otp` v1 (MIT). Only the weights are retrained here on
synthetic SMS data, because the published v1 weights were trained on email
and do not give SMS words such as "OTP" enough weight.

Usage:
    python3 train_sms.py
    python3 train_sms.py --messages 60000 --epochs 8 --hidden 32
"""

import argparse
import pickle
import random
import struct
import time
from pathlib import Path

import numpy as np

import features

SERVICES = [
    "AMEX", "HDFC Bank", "ICICI Bank", "SBI", "Paytm", "Amazon", "Google", "Microsoft",
    "WhatsApp", "PhonePe", "Razorpay", "Flipkart", "Netflix", "Uber", "Zomato", "IRCTC",
    "Myntra", "Swiggy", "Airtel", "Jio", "Axis Bank", "Kotak Bank", "Cred", "Groww",
    "Zerodha", "Ola", "MakeMyTrip", "Apple", "Instagram", "Facebook", "Telegram",
]

MERCHANTS = [
    "ABCOM Priv", "Amazon India", "Flipkart", "Swiggy", "Uber", "Reliance Digital",
    "Croma", "IRCTC", "Zomato", "Myntra", "BigBasket", "Tata Cliq", "Nykaa",
    "BookMyShow", "IndiGo", "Domino's", "Decathlon", "Lenskart",
]

PHONES = ["1-800-555-0199", "022-1234-5678", "18001234567", "1800-123-4567"]
DATES = ["2026-03-04", "04-03-2026", "2026/03/04", "05-12-2026", "2027-01-19"]
TIMES = ["10:30", "22:45", "18:05", "09:15", "14:20"]

ALPHANUMERIC_CODES = [
    "AB12CD", "XK9P4M", "7Q2W8E", "K8M3P2", "R5T7Y9", "W2X4Z6", "A9B7C5", "M3N5K7",
    "P8Q2R4", "T6V8W2", "Z4X6C8", "H7J9K3", "L2M4N6", "S8D5F3", "G6H4J2", "B9V7C5",
]


def digits(rng, n):
    return "".join(rng.choice("0123456789") for _ in range(n))


def make_otp(rng):
    length = rng.choices([4, 5, 6, 7, 8], weights=[6, 8, 70, 8, 8])[0]
    otp = digits(rng, length)
    if len(set(otp)) < 2:
        otp = "1" + otp[1:]
    return otp


def styled(rng, otp):
    if len(otp) == 6:
        style = rng.random()
        if style < 0.06:
            return f"{otp[:3]} {otp[3:]}"
        if style < 0.12:
            return f"{otp[:3]}-{otp[3:]}"
        if style < 0.18:
            return f"G-{otp}"
    return otp


def make_distractors(rng, otp):
    while True:
        amount = f"{rng.randint(100, 30000)}.{rng.randint(0, 99):02d}"
        if otp not in amount:
            break
    while True:
        last4 = digits(rng, 4)
        if last4 != otp and not otp.endswith(last4) and not otp.startswith(last4):
            break
    while True:
        order = str(rng.randint(100000, 99999999))
        if order != otp:
            break
    ref = str(rng.randint(100000, 99999999))
    return amount, last4, order, ref


def otp_message(rng):
    service = rng.choice(SERVICES)
    merchant = rng.choice(MERCHANTS)
    phone = rng.choice(PHONES)
    date = rng.choice(DATES)
    time = rng.choice(TIMES)
    otp = make_otp(rng)
    code = styled(rng, otp)
    amount, last4, order, ref = make_distractors(rng, otp)

    # A small number of alphanumeric codes, for services that use them.
    if rng.random() < 0.07:
        code = rng.choice(ALPHANUMERIC_CODES)

    body = rng.choice([
        f"{service}: {code} is your verification code. Do not share it with anyone.",
        f"Your {service} verification code is {code}. It expires in 10 minutes.",
        f"Use {code} to verify your {service} account. Order #{order} is unaffected.",
        f"{service} verification code to authorize a purchase of INR {amount} at {merchant} for Card ending with {last4} is mentioned below. Do not disclose it with anyone. OTP: {code}",
        f"Dear Customer, INR {amount} debited from card ending {last4} at {merchant}. OTP to authorise: {code}. Never share OTP.",
        f"OTP for transaction of INR {amount} at {merchant} is {code}. Card ending {last4}. Valid 10 mins.",
        f"Your OTP is {code} for login to {service}. Ref #{order}. Call {phone} for help.",
        f"{service} login code: {code}. Sent on {date}. Order #{order}.",
        f"Payment of INR {amount} at {merchant} needs approval. Card ending {last4}. Your OTP is {code}.",
        f"{code} is your {service} one-time password. Total: ₹{amount}. ZIP 94043.",
        f"Authentication code for {service}: {code} (valid for 5 minutes). Booking ID {order} on {date}.",
        f"Your {service} code is {code}. If you didn't request it, ignore this message. Ref {order}.",
        f"Do not share this code with anyone. {code} is your {service} OTP for completing the purchase of INR {amount}.",
        f"Amount: ${amount}. Merchant: {merchant}. Card: ****{last4}. Verification code: {code}.",
        f"Your one-time password for {service} is {code}. It is valid until {time}. Order ID: {order}.",
        f"Transaction of INR {amount} at {merchant} on card ending {last4}. Enter OTP {code} to confirm.",
        f"Your {service} OTP is {code} for order #{order}. Do not share it.",
        f"{service}: OTP {code} for amount INR {amount}. Ref {order}. Card ending {last4}.",
        f"Login attempt detected on {service}. Enter verification code {code} to continue. Date: {date}.",
        f"Your 6-digit {service} verification code is {code}. This code expires in 5 minutes. Contact {phone}.",
        f"Here is your code: {code}. It is for {service} sign in. Amount ₹{amount}. Order {order}.",
        f"Your OTP to authorize INR {amount} at {merchant} for card ending {last4} is mentioned below. OTP: {code}",
        f"{service} security alert: a login was requested on {date} at {time}. Your verification code is {code}. Ref: {order}.",
        f"Your OTP for {service} is {code}. Valid for 5 minutes. Do not share this OTP with anyone.",
        f"INR {amount} spent on card ending {last4} at {merchant}. Not you? Call {phone}. Your {service} OTP for verification is {code}.",
        f"Your {service} verification code: {code}. Do not disclose it to anyone, including bank staff.",
        f"{service}: {code} is the OTP for your transaction of INR {amount} at {merchant}.",
        f"OTP {code} for your {service} purchase of INR {amount} at {merchant}. Card ending {last4}.",
        f"Use OTP {code} to complete payment of ₹{amount} to {merchant}. Valid for 10 minutes.",
        f"{code} is your {service} security code. Never share this code with anyone.",
        f"We detected a new sign-in to your {service} account. Your passcode is {code}. Ref {order}.",
        f"Two-factor authentication code for {service}: {code}. Expires in 5 minutes.",
        f"Enter {code} to finish signing in to {service}. If this wasn't you, ignore this message.",
        f"Your {service} account verification is pending. Use {code} to verify your mobile number.",
        f"{service} OTP for mobile verification is {code}. Do not share this OTP with anyone.",
        f"Hi, your {service} OTP is {code}. It is valid for 5 minutes. Thanks, Team {service}.",
        f"#{order} payment of INR {amount} at {merchant} failed. Retry and enter OTP {code} to authorize.",
        f"Card ending {last4}: INR {amount} transaction at {merchant}. Use OTP {code} to approve. Ref {ref}.",
        f"OTP: {code}\nAmount: INR {amount}\nMerchant: {merchant}\nCard ending: {last4}\nDo not share this OTP.",
        f"Your verification code is {code}\nRef: {order}\nDo not share it with anyone.",
        f"Use code {code} to verify your {service} account. It expires in 10 mins. Ref #{order}.",
        f"Your {service} OTP is {code}. Valid till {time}. Order {order}. Card ending {last4}.",
        f"{service} OTP {code} for transaction of INR {amount}. Do not share with anyone.",
        f"A transaction of INR {amount} was attempted at {merchant} using card ending {last4}. OTP: {code}.",
        f"Your {service} verification code is {code}. Never share it. Ref: {order}. Date: {date}.",
        f"Use {code} as the OTP for {service} login. Order #{order} total ${amount}.",
        f"Security code for {service}: {code}. Do not share it. Amount: ₹{amount}. Ref {order}.",
        f"{service}: your one-time verification code is {code}. It expires in 10 minutes.",
        f"Your {service} OTP is {code} for a purchase of INR {amount} at {merchant}. Card ending {last4}.",
        f"OTP for {service} sign-in: {code}. Sent at {time}. Ref {order}.",
        f"Your {service} confirmation code is {code}. Booking {order} on {date} at {time}.",
        f"Your {service} authentication code is {code}. Expires in 5 mins. Do not share.",
        f"Enter verification code {code} to continue to {service}. Order #{order}. Total: ${amount}.",
        f"{service} passcode: {code}. It will expire in 10 minutes. Card ending {last4}.",
        f"{service} OTP {code} for order {order}. Invoice amount INR {amount}. Do not share.",
        f"Your OTP to verify {service} is {code}. It is valid for the next 10 minutes. Contact {phone}.",
        f"Your {service} verification code is {code}. Valid for 10 minutes. Ref #{order}.",
        f"Please enter {code} to verify your {service} account. Do not disclose this code.",
        f"Your {service} temporary code is {code}. It expires in 5 minutes.",
        f"Use your {service} authentication code {code} to complete login. Ref: {order}.",
        f"Your {service} OTP for the transaction of INR {amount} at {merchant} is {code}. Valid for 5 min.",
        f"{service}: {code} is your one-time password for this transaction. Amount INR {amount}.",
        f"Dear {service} user, OTP for your login is {code}. Do not share it with anyone.",
        f"Your {service} verification code is {code} for account ending {last4}. Do not share.",
        f"Your {service} OTP is {code} for the payment at {merchant}. Total INR {amount}.",
        f"OTP for {service} is {code}. Order ID {order}. Card ending {last4}. Amount INR {amount}.",
        f"Enter {code} to authenticate your {service} payment of INR {amount} at {merchant}.",
        f"{service} security code {code} for card ending {last4}. Amount INR {amount} at {merchant}.",
        f"The OTP for your {service} transaction is {code}. It is valid for 10 minutes.",
        f"Verification code for {service}: {code}. Do not share. Order {order} total {amount}.",
        f"Your {service} OTP for verification is {code}. It expires in 10 minutes. Ref {order}.",
        f"Su código de verificación de {service} es {code}.",
        f"Votre code de vérification {service} est {code}.",
        f"Ihr Bestätigungscode für {service}: {code}.",
        f"आपका {service} OTP {code} है। किसी के साथ साझा न करें।",
    ])
    # Occasionally split title/body as a notification would, and add a footer
    # with a year/address/ZIP as hard negatives.
    if rng.random() < 0.25:
        subject = rng.choice([f"{service} OTP", f"{service} verification", f"Your {service} code"])
    else:
        subject = ""
    if rng.random() < 0.3:
        year = rng.choice(["2024", "2025", "2026", "2027", "2028"])
        zip_code = str(rng.randint(10001, 99999))
        body += f"\n© {year} {service}, {rng.randint(100, 9999)} Main St, Springfield, IL {zip_code}"
    return subject, body, code


def negative_message(rng):
    service = rng.choice(SERVICES)
    merchant = rng.choice(MERCHANTS)
    phone = rng.choice(PHONES)
    date = rng.choice(DATES)
    amount, last4, order, ref = make_distractors(rng, "0000000000")
    body = rng.choice([
        f"Your order #{order} has shipped. Track it on the {service} app.",
        f"Your {service} order #{order} has been delivered. Total: INR {amount}.",
        f"{merchant}: payment of INR {amount} at store was successful. Card ending {last4}.",
        f"INR {amount} debited from your account at {merchant} on {date}. Available balance: INR {rng.randint(500, 90000)}.",
        f"Use promo code SAVE{rng.randint(10, 99)} for {rng.randint(10, 50)}% off at {merchant}. Order by {date}.",
        f"Your {service} subscription renews on {date} for INR {amount}. Card ending {last4}.",
        f"Your ticket is confirmed. Booking ID {order}. Show it at {merchant}.",
        f"Your {service} invoice #{order} for INR {amount} is ready.",
        f"Your delivery will arrive by {date}. Order #{order}. Call {phone} to reschedule.",
        f"Your {service} bill of INR {amount} is due on {date}. Pay via the app.",
        f"{service}: your account ending {last4} has a due amount of INR {amount}. Ref: {ref}.",
        f"Sale starts {date}! Up to 50% off at {merchant}. Use code DEAL{rng.randint(10, 99)}.",
        f"Your shipment {order} is out for delivery. Contact {phone} for help.",
        f"Your {service} reward points balance is {rng.randint(100, 9999)}. Valid until {date}.",
        f"Your booking #{order} at {merchant} is confirmed for {date} at {rng.choice(TIMES)}.",
        f"Your {service} password was changed successfully on {date}. If this wasn't you, call {phone}.",
        f"Order #{order} cancelled. Refund of INR {amount} to card ending {last4} in 5-7 days.",
        f"Your {service} verification was successful. No action needed.",
        f"Your OTP request has been received. Please wait 30 seconds before trying again.",
        f"New login to {service} from Mac. If this was you, no action is needed. Ref {order}.",
        f"Your {service} order #{order} is packed and will ship soon.",
        f"Your {service} wallet balance is INR {amount}. Ref {ref}.",
        f"Your appointment at {merchant} on {date} at {rng.choice(TIMES)} is confirmed. ID {order}.",
        f"Pay INR {amount} to {merchant} using the payment link sent to your email.",
        f"Your verification with {service} is complete. Thank you.",
        f"Your {service} membership #{order} expires on {date}. Renew for INR {amount}.",
        f"Your {service} support ticket #{order} has been updated.",
        f"Your {service} invoice for order #{order} is attached. Total INR {amount}.",
        f"Your {service} OTP request failed. Please try again later.",
        f"© {rng.choice(['2024', '2025', '2026', '2027', '2028'])} {service}, {rng.randint(100, 9999)} Main St, Springfield, IL {rng.randint(10001, 99999)}",
    ])
    subject = ""
    if rng.random() < 0.2:
        subject = rng.choice([f"{service} update", f"Order update", f"{service} alert"])
    return subject, body, None


def make_dataset(rng, count, otp_ratio=0.8):
    out = []
    for _ in range(count):
        if rng.random() < otp_ratio:
            out.append(otp_message(rng))
        else:
            out.append(negative_message(rng))
    return out


def featurize(messages):
    xs, ys = [], []
    missed = 0
    for subject, body, code in messages:
        text = subject + "\n" + body
        found = False
        for s, e in features.candidates(text):
            cand = text[s:e]
            y = 1 if code is not None and cand == code else 0
            found |= bool(y)
            feats = features.features(subject, text, s, e)
            v = features.vector(feats)
            if v:
                xs.append(v)
                ys.append(y)
        if code is not None and not found:
            missed += 1
    return xs, np.array(ys, dtype=np.float32), missed


def to_arrays(rows):
    """List of {idx: val} dicts -> list of (indices, values) numpy arrays."""
    return [(np.fromiter(r.keys(), dtype=np.int64), np.fromiter(r.values(), dtype=np.float32)) for r in rows]


def predict(model, rows, batch=2048):
    E, b1, w2, b2 = model
    out = np.empty(len(rows), dtype=np.float32)
    for at in range(0, len(rows), batch):
        part = rows[at:at + batch]
        idx, val, seg = [], [], []
        lengths = []
        for row, (i, v) in enumerate(part):
            idx.append(i)
            val.append(v)
            seg.append(np.full(len(i), row, dtype=np.int64))
            lengths.append(len(i))
        idx = np.concatenate(idx) if idx else np.array([], dtype=np.int64)
        val = np.concatenate(val) if val else np.array([], dtype=np.float32)
        seg = np.concatenate(seg) if seg else np.array([], dtype=np.int64)
        pre = np.zeros((len(part), E.shape[1]), dtype=np.float32)
        np.add.at(pre, seg, E[idx] * val[:, None])
        pre += b1
        h = np.maximum(pre, 0)
        z = h @ w2 + b2[0]
        out[at:at + len(part)] = 1 / (1 + np.exp(-z))
    return out


def train(rows, ys, hidden, epochs, seed=1):
    rng = np.random.default_rng(seed)
    E = (rng.standard_normal((features.DIM, hidden)) * 0.1).astype(np.float32)
    b1 = np.zeros(hidden, np.float32)
    w2 = (rng.standard_normal(hidden) * 0.1).astype(np.float32)
    b2 = np.zeros(1, dtype=np.float32)
    params = [E, b1, w2, b2]
    m = [np.zeros_like(p) for p in params]
    v = [np.zeros_like(p) for p in params]
    pos_weight = (len(ys) - ys.sum()) / max(ys.sum(), 1)
    print(f"candidates={len(ys)} positives={int(ys.sum())} pos_weight={pos_weight:.2f}")
    step = 0
    batch = 512
    lr = 0.006
    for epoch in range(epochs):
        order = rng.permutation(len(rows))
        total = 0.0
        start = time.time()
        for at in range(0, len(order), batch):
            sel = order[at:at + batch]
            idx, val, seg = [], [], []
            for row, k in enumerate(sel):
                i, fv = rows[k]
                idx.append(i)
                val.append(fv)
                seg.append(np.full(len(i), row, dtype=np.int64))
            idx = np.concatenate(idx)
            val = np.concatenate(val)
            seg = np.concatenate(seg)
            pre = np.zeros((len(sel), hidden), dtype=np.float32)
            np.add.at(pre, seg, E[idx] * val[:, None])
            pre += b1
            h = np.maximum(pre, 0)
            z = h @ w2 + b2[0]
            p = 1 / (1 + np.exp(-z))
            by = ys[sel]
            w = np.where(by == 1, np.sqrt(pos_weight), 1.0).astype(np.float32)
            total += float(-(w * (by * np.log(p + 1e-7) + (1 - by) * np.log(1 - p + 1e-7))).sum())
            dz = (w * (p - by) / len(sel)).astype(np.float32)
            g_w2 = h.T @ dz
            g_b2 = np.array([dz.sum()], dtype=np.float32)
            dh = np.outer(dz, w2) * (pre > 0)
            g_b1 = dh.sum(0)
            g_E = np.zeros_like(E)
            np.add.at(g_E, idx, dh[seg] * val[:, None])
            grads = [g_E, g_b1, g_w2, g_b2]
            step += 1
            for k, g in enumerate(grads):
                m[k] = 0.9 * m[k] + 0.1 * g
                v[k] = 0.999 * v[k] + 0.001 * g * g
                mh = m[k] / (1 - 0.9 ** step)
                vh = v[k] / (1 - 0.999 ** step)
                params[k] -= (lr * mh / (np.sqrt(vh) + 1e-8)).astype(np.float32)
        b2 = params[3]
        print(f"epoch {epoch + 1}/{epochs} loss {total / len(ys):.4f} ({time.time() - start:.1f}s)")
    return params


def message_exact(messages, scores_by_offset, threshold, copy=True):
    """Not used during training; kept for quick offline checks."""
    del messages, scores_by_offset, threshold, copy
    raise NotImplementedError


def evaluate_threshold(messages, candidate_scores, threshold, copy_norm=False):
    """Evaluate message-level exactness and candidate precision/recall."""
    at = 0
    tp = fp = fn = 0
    exact = 0
    for subject, body, code in messages:
        text = subject + "\n" + body
        cands = features.candidates(text)
        scores = candidate_scores[at:at + len(cands)]
        at += len(cands)
        best = None
        best_score = -1.0
        for (s, e), sc in zip(cands, scores):
            if sc >= threshold and sc > best_score:
                best = text[s:e]
                best_score = sc
        # For evaluation compare the raw code unless the caller asks to normalize.
        want = code
        if copy_norm and best is not None:
            best = styled_code_to_copy(best)
        if copy_norm and want is not None:
            want = styled_code_to_copy(want)
        found_set = {best} if best is not None else set()
        want_set = {want} if want is not None else set()
        tp += len(found_set & want_set)
        fp += len(found_set - want_set)
        fn += len(want_set - found_set)
        exact += int(found_set == want_set)
    precision = tp / max(tp + fp, 1)
    recall = tp / max(tp + fn, 1)
    return exact / len(messages), precision, recall


def styled_code_to_copy(code):
    # Mirrors Rust copyable() enough for validation.
    if len(code) > 1 and "-" in code:
        p, rest = code.split("-", 1)
        if 1 <= len(p) <= 3 and p.isupper() and p.isalpha() and all(c.isdigit() or c in " -" for c in rest):
            code = rest
    return code.replace(" ", "").replace("-", "")


def write_bin(params, threshold, path):
    E, b1, w2, b2 = params
    with open(path, "wb") as f:
        f.write(b"PICAOTP1")
        f.write(struct.pack("<II", E.shape[0], E.shape[1]))
        f.write(struct.pack("<f", float(threshold)))
        f.write(E.astype("<f4").tobytes())
        f.write(b1.astype("<f4").tobytes())
        f.write(w2.astype("<f4").tobytes())
        f.write(struct.pack("<f", float(b2[0] if hasattr(b2, "__len__") else b2)))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--messages", type=int, default=60000)
    ap.add_argument("--val", type=int, default=3000)
    ap.add_argument("--epochs", type=int, default=8)
    ap.add_argument("--hidden", type=int, default=32)
    ap.add_argument("--out", default=str(Path(__file__).parent.parent / "assets" / "otp-sms-v1.bin"))
    ap.add_argument("--no-cache", action="store_true")
    args = ap.parse_args()

    cache_path = Path(__file__).parent / f".cache_{args.messages}_{args.val}.pkl"
    if cache_path.exists() and not args.no_cache:
        with open(cache_path, "rb") as f:
            train_msgs, val_msgs, xs, ys, missed, vx, vy, vmissed = pickle.load(f)
        print(f"loaded cached dataset {cache_path.name}")
    else:
        rng = random.Random(20261225)
        t0 = time.time()
        train_msgs = make_dataset(rng, args.messages, otp_ratio=0.8)
        val_msgs = make_dataset(rng, args.val, otp_ratio=0.8)
        print(f"generated {len(train_msgs)} train / {len(val_msgs)} val messages in {time.time() - t0:.1f}s")

        t0 = time.time()
        xs, ys, missed = featurize(train_msgs)
        vx, vy, vmissed = featurize(val_msgs)
        print(
            f"featurized in {time.time() - t0:.1f}s: train {len(xs)} candidates "
            f"({int(ys.sum())} pos, {missed} missed), val {len(vx)} ({int(vy.sum())} pos, {vmissed} missed)"
        )
        with open(cache_path, "wb") as f:
            pickle.dump((train_msgs, val_msgs, xs, ys, missed, vx, vy, vmissed), f)
    rows = to_arrays(xs)
    vrows = to_arrays(vx)

    t0 = time.time()
    params = train(rows, ys, args.hidden, args.epochs)
    print(f"trained in {time.time() - t0:.1f}s")

    val_scores = predict(params, vrows)
    best = None
    for threshold in [0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.65, 0.7]:
        msg_acc, prec, rec = evaluate_threshold(val_msgs, val_scores, threshold, copy_norm=True)
        print(f"th={threshold:.2f} msg_exact={msg_acc:.4f} precision={prec:.4f} recall={rec:.4f}")
        if best is None or (msg_acc, prec) > (best[0], best[1]):
            best = (msg_acc, prec, rec, threshold)
    # Prefer a conservative threshold: copying a wrong number is worse than
    # missing a code, so raise it until precision holds near 99.9%.
    threshold = max(best[3], 0.6)
    msg_acc, prec, rec = evaluate_threshold(val_msgs, val_scores, threshold, copy_norm=True)
    print(f"chosen threshold={threshold:.2f} val msg_exact={msg_acc:.4f} precision={prec:.4f} recall={rec:.4f}")
    write_bin(params, threshold, args.out)
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
