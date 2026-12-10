"""Turn openapi.json into a flat list of operations (shared by the SDK generators)."""

import json
import re

METHODS = ("get", "post", "put", "patch", "delete")
VERB = {"get": "get", "post": "create", "put": "update", "patch": "update", "delete": "delete"}


def snake(s):
    s = re.sub(r"[^0-9a-zA-Z]+", "_", s)
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s)
    return s.strip("_").lower()


def _literals(path):
    segs = [x for x in path.split("/") if x]
    segs = segs[2:]  # drop "api", "v1" / "oauth2"
    if path.startswith("/api/oauth2"):
        segs = ["oauth2"] + segs
    return segs


def _name(method, path, item, all_paths):
    segs = _literals(path)
    if len(segs) > 2 and segs[0] == "servers" and segs[1] == "{id}":
        segs = segs[2:]  # the server id is implied by the server_id argument
    lits = [snake(x.replace(".json", "")) for x in segs if not x.startswith("{")]
    lits = [x for x in lits if x != "well_known"] or ["root"]
    ends_param = segs[-1].startswith("{")
    verb = VERB[method]
    qnames = {p["name"] for p in item[method].get("parameters", []) if p["in"] == "query"}
    if (
        method == "get"
        and not ends_param
        and (any(p.startswith(path + "/{") for p in all_paths) or qnames & {"page", "cursor"})
    ):
        verb = "list"
    if method == "post" and not ends_param and "get" not in item and len(lits) > 1:
        # action endpoint, e.g. POST /ads/campaigns/{id}/pause -> pause_ads_campaigns
        return f"{lits[-1]}_{'_'.join(lits[:-1])}"
    return f"{verb}_{'_'.join(lits)}"


def load(spec_path):
    spec = json.load(open(spec_path))
    ops, seen = [], {}
    for path, item in spec["paths"].items():
        for method in METHODS:
            o = item.get(method)
            if not o:
                continue
            name = _name(method, path, item, spec["paths"])
            if name in seen and seen[name] == path.rsplit("/", 1)[0]:
                name += "_by_id"  # e.g. DELETE /passwords vs DELETE /passwords/{passwordId}
            if name in seen and path.startswith("/api/v1/servers/{id}/"):
                verb, _, rest = name.partition("_")
                name = f"{verb}_server_{rest}"
            if name in seen and path.endswith("}"):
                name += "_by_id"
            if name in seen:
                name += "_" + method
            assert name not in seen, name
            seen[name] = path
            params = o.get("parameters", [])
            server_scoped = path.startswith("/api/v1/servers/{id}")
            # (name in the URL template, snake_case argument name); /servers/{id} -> server_id
            path_params = [
                (p["name"], "server_id" if server_scoped and p["name"] == "id" else snake(p["name"]))
                for p in params
                if p["in"] == "path"
            ]
            query = [
                {"name": p["name"], "type": p.get("schema", {}).get("type", "string")}
                for p in params
                if p["in"] == "query"
            ]
            body = o.get("requestBody")
            ctype = next(iter(body["content"])) if body else None
            qnames = {q["name"] for q in query}
            ok = o.get("responses", {}).get("200") or o.get("responses", {}).get("201") or {}
            rs = ok.get("content", {}).get("application/json", {}).get("schema", {})
            # Typed response: a component name, an inline object schema with properties, or None.
            if "$ref" in rs:
                response = {"ref": rs["$ref"].rsplit("/", 1)[1]}
            elif rs.get("properties"):
                response = {"schema": rs}
            else:
                response = None
            ops.append(
                {
                    "tag": o.get("tags", ["Misc"])[0],
                    "ns": snake(o.get("tags", ["Misc"])[0]),
                    "name": name,
                    "method": method.upper(),
                    "path": path,
                    "path_params": path_params,
                    "query": query,
                    "body": ctype,
                    "body_required": bool(body and body.get("required")),
                    "summary": " ".join((o.get("summary") or "").split()),
                    "scopes": o.get("x-scopes", []),
                    "public": o.get("security") == [],
                    "response": response,
                    "paginated": "cursor" if "cursor" in qnames else ("page" if "page" in qnames else None),
                }
            )
    return spec, ops
