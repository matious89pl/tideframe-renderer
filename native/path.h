// Included by graphics.m. Path records are move, line, cubic, quadratic and
// close, each followed by its absolute coordinates in local user space.
bool tf_path(void *ptr, const double *data, size_t count, uint32_t rgb,
             double stroke, uint8_t cap, uint8_t join, bool evenodd) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextBeginPath(g);
    while (count) {
        double op = *data++;
        --count;
        size_t n;
        if (op == 0 && count >= 2) {
            CGContextMoveToPoint(g, data[0], data[1]);
            n = 2;
        } else if (op == 1 && count >= 2) {
            CGContextAddLineToPoint(g, data[0], data[1]);
            n = 2;
        } else if (op == 2 && count >= 6) {
            CGContextAddCurveToPoint(g, data[0], data[1], data[2], data[3], data[4], data[5]);
            n = 6;
        } else if (op == 3 && count >= 4) {
            CGContextAddQuadCurveToPoint(g, data[0], data[1], data[2], data[3]);
            n = 4;
        } else if (op == 4) {
            CGContextClosePath(g);
            n = 0;
        } else {
            CGContextBeginPath(g);
            return false;
        }
        count -= n;
        data += n;
    }
    double r = ((rgb >> 16) & 255) / 255., b = (rgb & 255) / 255., green = ((rgb >> 8) & 255) / 255.;
    if (stroke > 0) {
        CGContextSetLineWidth(g, stroke);
        CGContextSetLineCap(g, (CGLineCap)cap);
        CGContextSetLineJoin(g, (CGLineJoin)join);
        CGContextSetMiterLimit(g, 4); // SVG initial stroke-miterlimit
        CGContextSetRGBStrokeColor(g, r, green, b, 1);
        CGContextStrokePath(g);
    } else {
        CGContextSetRGBFillColor(g, r, green, b, 1);
        if (evenodd) CGContextEOFillPath(g);
        else CGContextFillPath(g);
    }
    return true;
}
