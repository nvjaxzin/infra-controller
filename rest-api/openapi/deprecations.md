# Deprecations

NICo REST API maintains backward compatibility with the previous versions. Any breaking changes are announced using deprecation notices.

## Attribute Deprecation

When an attribute of an API object is being deprecated:

Each object that contains the attribute should include a `deprecations` attribute containing an array of deprecation notices (one for each deprecation in effect) when returned by the API:

```json
{
    "deprecations": [
        {
            "attribute": "displayName",
            "replacedBy": "orgDisplayName",
            "takeActionBy": "2026-06-08T00:00:00Z",
            "notice": "`displayName` has been deprecated in favor of `orgDisplayName`. Please take action prior to the specified date"
        }
    ]
}
```

## Endpoint Deprecation

When an API endpoint is being deprecated:

Each object returned by the API endpoint should include a `deprecations` attribute containing an array of deprecation notices:

```json
{
    "deprecations": [
        {
            "endpoint": "POST /org/:orgName/nico/infrastructure-provider",
            "takeActionBy": "2026-06-08T00:00:00Z",
            "notice": "`POST /org/:orgName/nico/infrastructure-provider` has been deprecated. Please take action prior to the specified date"
        }
    ]
}
```

If a deprecated attribute/endpoint or query param has no replacement, the `replacedBy` field will not be populated.

## Query Param Deprecation

When a query param is being deprecated:

Each object returned by the API endpoint that accepts the query param should include a `deprecations` attribute containing an array of deprecation notices:

```json
{
    "deprecations": [
        {
            "queryParam": "includeUsageStats",
            "replacedBy": "includeUsage",
            "takeActionBy": "2026-06-08T00:00:00Z",
            "notice": "`includeUsageStats` has been deprecated in favor of `includeUsage`. Please take action prior to the specified date"
        }
    ]
}
```

## Guidance for Users

If the deprecated item is an attribute that belongs to a request object used for create/update API endpoints:
  - If a new attribute is introduced, either the new or deprecated attribute can be specified in request until expiry date
  - If both new and deprecated attributes are specified in request data at the same time, an HTTP 400 response is returned informing preference for the new attribute
  - Once the take action by date has passed and the deprecated attribute is included in create/update request, an HTTP 400 response is returned informing that the attribute has been deprecated

## Active Deprecations

Endpoints that have deprecations will be grouped here. Following deprecations are in effect:

- Currently there are no active deprecations

## Recent Deprecations

Following deprecations were introduced in the recent past:

### Site

- `rackLevelAdministration` capability attribute was deprecated in favor of `flow` and was removed on May 13th, 2026 0:00 UTC. Please use `flow` instead.
- `isRackLevelAdministrationEnabled` query parameter was deprecated in favor of `isFlowEnabled` and was removed on May 13th, 2026 0:00 UTC. Please use `isFlowEnabled` instead.
