package cn.edu.wzpt.thesis.validation;

import java.util.List;

public class ThesisValidationException extends RuntimeException {
    private final List<String> errors;

    public ThesisValidationException(List<String> errors) {
        super(String.join("; ", errors));
        this.errors = List.copyOf(errors);
    }

    public List<String> errors() {
        return errors;
    }
}
