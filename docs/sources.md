# Online storage as a source

Study for [issue 181](https://github.com/power-llama/power-llama/issues/181), December 2026: does the interface of the
plugins of sources suit WebDAV, S3 and the others of [issue 84](https://github.com/power-llama/power-llama/issues/84)?

**Yes for finding files. Accounts are missing, and fit in without changing the rest.** The requests and the lists of
WebDAV and S3 are written as tests in `code/source` of
[power-llama/plugins](https://github.com/power-llama/plugins), with answers made by hand: no real server was asked.

## What is there

| Need | WebDAV | S3 | API of a service |
| --- | --- | --- | --- |
| request | `PROPFIND`, header `Depth`, a body in XML | `GET` with `prefix` and `delimiter` | `GET` or `POST`, JSON |
| answer | 207, XML | XML, by pages | JSON, often by pages |
| folders | collections | common prefixes | identifiers |

A plugin asks with any of these methods, with headers and a body. It gets the status, the headers and the body, and may answer
with another request, 50 at most for a question: this is how pages are read. Results are files or folders, which open when
asked, at any depth. A folder is also added with all those below.

## What accounts need

- **The description says what the plugin needs**: an address, or fixed servers, and a kind of account. The program
  shows the fields. The address that the user types is then the only server that is allowed, even on the local network.
- **The program keeps the secrets, in the keyring of the system, and the plugin never sees them.** A request, or a file of
  the results, only says that it needs the account. The program then adds what its kind asks for:
  - a name and a password: the header `Authorization`, for WebDAV;
  - keys: a signature of each request, for S3. It covers the method, the address, the date and some headers: only the
    program has them all at the end, so a plugin could not do it, nor should it, as it needs the secret key;
  - a token: OAuth, through the browser. The program must be registered with the service, which has its own rules.
- **Redirections** to another server never get any of this. Today none is followed.
- **Playing**: `src/audio/stream` has to add the same thing to its own requests, signed again at each one, and to
  ask for a part of a file to seek in it. An entry of the playlist must name its account, never hold its secret.

This is a new version of the interface: plugins that need an account ask for it, so older programs do not install them, and
those without an account do not change.
