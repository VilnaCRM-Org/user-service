<?php

declare(strict_types=1);

namespace App\Shared\Application\Normalizer;

use App\User\Domain\Exception\UserNotFoundException;
use GraphQL\Error\Error;
use GraphQL\Error\FormattedError;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final readonly class NotFoundExceptionNormalizer implements NormalizerInterface
{
    public const NOT_FOUND_CODE = 'NOT_FOUND';
    private const NOT_FOUND_STATUS = 404;
    private const USER_IRI_SEGMENT = '/users/';

    public function __construct(
        private TranslatorInterface $translator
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
        $exception = $object->getPrevious();
        $errorMessage = $exception->getMessage();

        $pattern = '/Item (.*?) not found./';
        preg_match($pattern, $errorMessage, $matches);

        $id = $matches[1] ?? 'unknown';

        $translatedMessage = $this->translator->trans(
            'error.not.found.graphql',
            ['id' => $id]
        );

        $error = FormattedError::createFromException($object);
        $error['message'] = $translatedMessage;
        $error['extensions'] = array_merge(
            $error['extensions'] ?? [],
            [
                'code' => $this->resolveCode($id),
                'status' => self::NOT_FOUND_STATUS,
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
            instanceof NotFoundHttpException;
    }

    /**
     * @return array<true>
     *
     * @psalm-return array{'GraphQL\\Error\\Error'::class: true}
     */
    #[\Override]
    public function getSupportedTypes(?string $format): array
    {
        return [Error::class => true];
    }

    private function resolveCode(string $id): string
    {
        if (str_contains($id, self::USER_IRI_SEGMENT)) {
            return UserNotFoundException::ERROR_CODE;
        }

        return self::NOT_FOUND_CODE;
    }
}
