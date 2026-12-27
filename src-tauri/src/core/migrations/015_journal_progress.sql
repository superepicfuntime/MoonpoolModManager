CREATE TABLE journal_progress (
    journal_id INTEGER NOT NULL REFERENCES operation_journal(id) ON DELETE CASCADE,
    entry_index INTEGER NOT NULL,
    entry TEXT NOT NULL,
    PRIMARY KEY (journal_id, entry_index)
) WITHOUT ROWID;
