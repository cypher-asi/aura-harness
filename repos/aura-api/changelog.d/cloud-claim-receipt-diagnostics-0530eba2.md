### Distinguish unusable node receipts from invalid capabilities

Claim and reclaim failures now name invalid tools or features. For unusable receipts the API logs a fixed reason (failed command, empty, oversized or undecodable output) without recording command output or credentials.
