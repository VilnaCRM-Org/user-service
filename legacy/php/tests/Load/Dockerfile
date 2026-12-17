FROM golang:1.26.11-alpine@sha256:ecb67f987aa1a57794c91d19ade7ae0209f2f0f5496aaef9e6ae85ddf92d02ab AS builder

RUN apk add --no-cache git

RUN go install go.k6.io/xk6/cmd/xk6@v1.4.1 && \
    xk6 build v1.8.3 --with github.com/avitalique/xk6-file@v1.6.1 \
              --with github.com/mstoykov/xk6-counter@v0.0.1

FROM grafana/k6:1.8.3@sha256:2cd9cd09e4119340a122aaf06f30cf3009c19db23b87954909fba0d3eda58e08

COPY --from=builder /go/k6 /usr/bin/k6
