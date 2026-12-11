# Security

QVERSE is an early research prototype, not an untrusted-code sandbox.

Run only against a dedicated, disposable local PostgreSQL instance. Never use a production DSN, a shared database, or credentials with access to real data. The provided Compose service uses a throwaway local instance with a development-only password.

Schema files execute trusted DDL and can contain arbitrary statements. Use only unqualified fixture DDL with no transaction control, DML, external functions, or changes to global state. A read-only transaction around comparison is a defense in depth, not an isolation boundary. Replay also executes SQL embedded in the witness: review the file before running it.

Schema cleanup is best effort; process crashes and SQL errors may leave artifacts. Discard the database after testing. PostgreSQL statement timeouts do not bound every resource or total runtime.

Do not commit real credentials, sensitive datasets or private witness files. Report security issues privately through GitHub's repository security reporting when available.
