<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Converter;

use Webauthn\CredentialRecord;
use Webauthn\PublicKeyCredential;
use Webauthn\PublicKeyCredentialCreationOptions;
use Webauthn\PublicKeyCredentialOptions;
use Webauthn\PublicKeyCredentialRequestOptions;

interface PasskeyJsonConverterInterface
{
    /**
     * @return array<string, scalar|array|null>
     */
    public function optionsToArray(PublicKeyCredentialOptions $options): array;

    public function encodeOptions(PublicKeyCredentialOptions $options): string;

    public function decodeCreationOptions(string $json): PublicKeyCredentialCreationOptions;

    public function decodeRequestOptions(string $json): PublicKeyCredentialRequestOptions;

    /**
     * @param array<string, scalar|array|null> $credential
     */
    public function decodeCredential(array $credential): PublicKeyCredential;

    public function encodeCredentialRecord(CredentialRecord $credentialRecord): string;

    public function decodeCredentialRecord(string $json): CredentialRecord;
}
