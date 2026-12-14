# syntax=docker/dockerfile:1.7
# noVNC for the P1 client tests: the noVNC web client served by websockify,
# which forwards to utsushi-solo over plain TCP. Only run, never shipped.
FROM python:3.13-slim@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7
RUN pip install --no-cache-dir websockify==0.13.0
ADD --checksum=sha256:b1003a11b6e6e8d8f7f5e5586daae7f8ca651d8aee0aa155ff9ac841c48f52c6 \
    https://github.com/novnc/noVNC/archive/refs/tags/v1.7.0.tar.gz /tmp/novnc.tar.gz
RUN tar -xzf /tmp/novnc.tar.gz -C /opt && mv /opt/noVNC-1.7.0 /opt/novnc && rm /tmp/novnc.tar.gz
EXPOSE 6080
CMD ["sh", "-c", "exec websockify --web /opt/novnc 6080 \"$VNC_TARGET\""]
