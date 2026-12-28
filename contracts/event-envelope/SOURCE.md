# Event envelope contract

The samples (`valid/`, `invalid/`) and `manifest.json` are copied from the `producer-kit`
directory of `VilnaCRM-Org/notification-service`, commit
`983b8c65d6712ec05521872dbc0883f3a52ad4bd`. They are the consumer's view of the envelope.

`schema.json` is written here from those samples and from the envelope that this service produces:
`{"id","type","occurredAt","data"}`, with the optional `userId` and `projectId`. A value is at most
64 KiB. Two rules of the samples cannot be said in JSON Schema and are checked by the test: a
value has to be JSON, and no member may appear twice.

To update, copy the files again, record the new commit here and run
`cargo test -p shared-application contract`.

bootstrap-infrastructure prepares the envelope contract of the platform (the file v1.schema.json
in a directory of the same name) in its pull request 902 (read at commit
`2f9d83f3`). It is stricter for a producer: `id` is a UUID v5 or v7, `occurredAt` ends in `Z`,
`data` is an object without an email, password, token or secret member. The events of this service
conform to it. This directory stays the lenient view of a consumer; add the released schema here
when that pull request is merged.
