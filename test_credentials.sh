#!/usr/bin/env bash
# Test Google Calendar API credentials from the host machine.
# Usage:
#   ./test_credentials.sh <access_token>
#   ./test_credentials.sh --refresh <refresh_token>
#
# Reads GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET from .env file.

set -euo pipefail

NOW=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
EVENTS_URL="https://www.googleapis.com/calendar/v3/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults=10&fields=items(summary,start,end,location)&timeZone=Asia/Jerusalem&timeMin=${NOW}"
CALENDAR_LIST_URL="https://www.googleapis.com/calendar/v3/users/me/calendarList"

# Load .env if present
if [[ -f .env ]]; then
    # shellcheck disable=SC1091
    source .env
fi

if [[ -z "${GOOGLE_CLIENT_ID:-}" || -z "${GOOGLE_CLIENT_SECRET:-}" ]]; then
    echo "Error: GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET must be set in .env or environment"
    exit 1
fi

refresh_token() {
    local rt="$1"
    echo "Refreshing access token..."
    response=$(curl -s -X POST https://oauth2.googleapis.com/token \
        -d "client_id=${GOOGLE_CLIENT_ID}" \
        -d "client_secret=${GOOGLE_CLIENT_SECRET}" \
        -d "refresh_token=${rt}" \
        -d "grant_type=refresh_token")

    echo "Token response:"
    echo "$response" | python3 -m json.tool 2>/dev/null || echo "$response"

    # Extract new access token
    new_token=$(echo "$response" | python3 -c "import sys,json; print(json.load(sys.stdin).get('access_token',''))" 2>/dev/null || true)
    if [[ -n "$new_token" ]]; then
        echo ""
        echo "New access token: ${new_token:0:10}...${new_token: -4}"
        echo ""
        echo "Fetching calendar events with new token..."
        fetch_events "$new_token"
    fi
}

fetch_events() {
    local token="$1"
    echo "GET $EVENTS_URL"
    echo "Authorization: Bearer ${token:0:10}...${token: -4}"
    echo ""

    http_code=$(curl -s -o /tmp/cal_response.json -w "%{http_code}" \
        -H "Authorization: Bearer ${token}" \
        "$EVENTS_URL")

    echo "HTTP $http_code"
    python3 -m json.tool /tmp/cal_response.json 2>/dev/null || cat /tmp/cal_response.json
    rm -f /tmp/cal_response.json
}

list_calendars() {
    local token="$1"
    echo "GET $CALENDAR_LIST_URL"
    echo "Authorization: Bearer ${token:0:10}...${token: -4}"
    echo ""

    http_code=$(curl -s -o /tmp/cal_response.json -w "%{http_code}" \
        -H "Authorization: Bearer ${token}" \
        "$CALENDAR_LIST_URL")

    echo "HTTP $http_code"
    python3 -m json.tool /tmp/cal_response.json 2>/dev/null || cat /tmp/cal_response.json
    rm -f /tmp/cal_response.json
}

# Parse arguments
if [[ $# -lt 1 ]]; then
    echo "Usage:"
    echo "  $0 <access_token>              # Fetch upcoming events"
    echo "  $0 --list <access_token>        # List all calendars"
    echo "  $0 --refresh <refresh_token>    # Refresh token, then fetch"
    exit 1
fi

case "$1" in
    --refresh)
        [[ $# -lt 2 ]] && { echo "Error: --refresh requires a refresh token"; exit 1; }
        refresh_token "$2"
        ;;
    --list)
        [[ $# -lt 2 ]] && { echo "Error: --list requires an access token"; exit 1; }
        list_calendars "$2"
        ;;
    *)
        fetch_events "$1"
        ;;
esac
