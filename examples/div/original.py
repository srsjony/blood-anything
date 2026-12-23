def div_u64(a, b):
    """Integer division; raises ZeroDivisionError when b is zero."""
    if b == 0:
        raise ZeroDivisionError("division by zero")
    return a // b
