<?php

declare(strict_types=1);

namespace App\Shared\Application\Normalizer;

use App\User\Domain\Exception\DomainException;
use GraphQL\Error\Error;
use GraphQL\Error\FormattedError;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final readonly class DomainExceptionNormalizer implements NormalizerInterface
{
    private const DEFAULT_STATUS = 400;

    /**
     * @param array<class-string<DomainException>, int> $exceptionToStatus
     */
    public function __construct(
        private TranslatorInterface $translator,
        private array $exceptionToStatus
    ) {
    }

    /**
     * @param Error $object
     * @param string|null $format
     * @param array<string,array<string>> $context
     *
     * @return array<string, array<string, int|string>|string>
     */
    #[\Override]
    public function normalize(
        mixed $object,
        mixed $format = null,
        array $context = []
    ): array {
        /** @var DomainException $exception */
        $exception = $object->getPrevious();
        $translatedMessage = $this->translator->trans(
            $exception->getTranslationTemplate(),
            $exception->getTranslationArgs()
        );

        $error = FormattedError::createFromException($object);
        $error['message'] = $translatedMessage;
        $error['extensions'] = array_merge(
            $error['extensions'] ?? [],
            $exception->getErrorExtensions(),
            [
                'code' => $exception->getErrorCode(),
                'status' => $this->exceptionToStatus[$exception::class]
                    ?? self::DEFAULT_STATUS,
            ]
        );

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
        return $data instanceof Error && $data->getPrevious()
            instanceof DomainException;
    }

    /**
     * @return array<false>
     *
     * @psalm-return array{'GraphQL\\Error\\Error'::class: false}
     */
    #[\Override]
    public function getSupportedTypes(?string $format): array
    {
        return [Error::class => false];
    }
}
