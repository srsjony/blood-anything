def clamp_i64(x, lo, hi):
    """Clamp x into [lo, hi]; raises ValueError when lo > hi."""
    if lo > hi:
        raise ValueError("lo must not exceed hi")
    if x < lo:
        return lo
    if x > hi:
        return hi
    return x
