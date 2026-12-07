### Chat costs distinguish API estimates from charges

##### Fixed

- Chat totals use recorded calls and published model rates, including cached input and per-request long-context rates. A recorded dollar amount replaces the estimate for that call. When a saved session lacks enough usage or pricing information, chat names the excluded calls instead of showing `+?`. This changes the display, not billing.
