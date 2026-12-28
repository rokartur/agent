FROM nginx:1-alpine
COPY . /usr/share/nginx/html
RUN cd /usr/share/nginx/html && mv nginx.conf /etc/nginx/conf.d/default.conf && rm Dockerfile && nginx -t
