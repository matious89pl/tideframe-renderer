// Match the sampling density of the enclosing camera and export scale.
double tf_projection_scale(void *ptr) {
    CGAffineTransform t = CGContextGetCTM(canvas(ptr)->ctx);
    return MAX(hypot(t.a, t.b), hypot(t.c, t.d));
}
