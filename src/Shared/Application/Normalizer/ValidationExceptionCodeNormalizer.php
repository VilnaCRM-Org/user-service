<?php

declare(strict_types=1);

namespace App\Shared\Application\Normalizer;

use ApiPlatform\Validator\Exception\ConstraintViolationListAwareExceptionInterface;
use App\Shared\Application\Validator\Constraint\UniqueEmail;
use App\User\Domain\Exception\DuplicateEmailException;
use GraphQL\Error\Error;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;
use Symfony\Component\Validator\ConstraintViolation;

/**
 * Decorates API Platform's GraphQL validation exception normalizer and adds
 * `extensions.code` to the error, plus `code` to the violations that have a
 * stable code. `message`, `extensions.status` and `violations` stay as they are.
 */
final readonly class ValidationExceptionCodeNormalizer implements
    NormalizerInterface
{
    public const VALIDATION_FAILED_CODE = 'VALIDATION_FAILED';

    private const VIOLATION_CODES = [
        UniqueEmail::class => DuplicateEmailException::ERROR_CODE,
    ];

    public function __construct(private NormalizerInterface $inner)
    {
    }

    /**
     * @param Error $object
     * @param string|null $format
     * @param array<string,array<string>> $context
     *
     * @return array<array-key, array<array-key, array<array-key, string>|int|string>|string>
     */
    #[\Override]
    public function normalize(
        mixed $object,
        mixed $format = null,
        array $context = []
    ): array {
        $error = $this->inner->normalize($object, $format, $context);
        /** @var ConstraintViolationListAwareExceptionInterface $exception */
        $exception = $object->getPrevious();

        $error['extensions']['code'] = self::VALIDATION_FAILED_CODE;
        $this->addViolationCodes($error, $exception);

        return $error;
    }

    /**
     * @param object $data
     * @param string|null $format
     * @param array<string> $context
     */
    #[\Override]
    public function supportsNormalization(
        mixed $data,
        mixed $format = null,
        array $context = []
    ): bool {
        return $this->inner->supportsNormalization($data, $format, $context);
    }

    /**
     * @return array<class-string|'*'|'object'|null, bool|null>
     */
    #[\Override]
    public function getSupportedTypes(?string $format): array
    {
        return $this->inner->getSupportedTypes($format);
    }

    /**
     * @param array<array-key, array<array-key, array<array-key, string>|int|string>|string> $error
     */
    private function addViolationCodes(
        array &$error,
        ConstraintViolationListAwareExceptionInterface $exception
    ): void {
        $index = 0;
        foreach ($exception->getConstraintViolationList() as $violation) {
            $code = $this->violationCode($violation);
            if ($code !== null) {
                $error['extensions']['violations'][$index]['code'] = $code;
            }
            ++$index;
        }
    }

    private function violationCode(object $violation): ?string
    {
        if (!$violation instanceof ConstraintViolation) {
            return null;
        }

        $constraint = $violation->getConstraint();

        return $constraint === null
            ? null
            : (self::VIOLATION_CODES[$constraint::class] ?? null);
    }
}
